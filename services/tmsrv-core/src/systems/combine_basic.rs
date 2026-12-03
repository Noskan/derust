//! Safe Rust ports of `_MSG_CombineItem`, `_MSG_CombineItemAgatha`, `_MSG_CombineItemAilyn`, `_MSG_CombineItemTiny`.

use crate::combine::{match_combine, match_combine_agatha, match_combine_ailyn, match_combine_tiny};
use crate::dispatch::unicast::{send_client_message, send_etc};
use crate::items::sanc::set_item_sanc;
use crate::loaders::language::LangArg;
use crate::systems::combine_state::{
    CombineContext, CombineHandlerSink, DN_D_COST, NN_COMBINE_FAILED, NN_PROCESSING_COMPLETE, NN_WRONG_COMBINATION,
    SS_COMBINE_SUCCEED, consume_combine_slots, emit_combine_log, log_combine_inputs, log_combine_success_item,
    roll_combine_115, send_carry_slot, send_combine_complete, send_combine_lang, send_combine_lang_ratio,
    set_carry_only, validate_combine_inputs, write_carry_and_send,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::MAX_ITEMLIST;

/// Executes `_MSG_CombineItem` (`_MSG_CombineItem.cpp`, Ancient upgrade + jewel).
pub fn exec_msg_combine_item(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_Combine - item remove or changed.") else {
        return;
    };
    let comp = ctx.state.cfg.comp_rates.clone();
    let combine = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.match_combine_fast(&pkt.items, ctx.sess.world.item_list, &comp)
    } else {
        match_combine(&pkt.items, ctx.sess.world.item_list, &comp)
    };
    if combine == 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, false);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine anct. ***");
    let rnd = roll_combine_115(ctx);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;

    if rnd <= combine || ctx.state.cfg.local_server {
        let itemindex = i32::from(pkt.items[0].index);
        let extra = ctx
            .sess
            .world
            .item_list
            .get(itemindex)
            .map_or(0, |e| i32::from(e.extra));
        if extra <= 0 || extra >= MAX_ITEMLIST as i32 {
            let mut p = 0usize;
            push_b(
                &mut *ctx.state.msg_buf,
                &mut p,
                b"err,msg_combine - extra item index wrong ",
            );
            push_i(&mut *ctx.state.msg_buf, &mut p, itemindex);
            emit_combine_log(&ctx.state.msg_buf[..p], cstr_bytes(&acc), ip, true, sink);
            return;
        }
        let ipos = i32::from(pkt.inven_pos[0]) as usize;
        let joia = i32::from(pkt.items[1].index) - 2441;
        if !(0..=3).contains(&joia) {
            let mut p = 0usize;
            push_b(&mut *ctx.state.msg_buf, &mut p, b"err,msg_combine - stone wrong ");
            push_i(&mut *ctx.state.msg_buf, &mut p, joia);
            emit_combine_log(&ctx.state.msg_buf[..p], cstr_bytes(&acc), ip, true, sink);
            return;
        }

        let mut out_item = pkt.items[0];
        out_item.index = (joia + extra) as i16;
        let _ = set_item_sanc(&mut out_item, 7, 0);
        set_carry_only(ctx, conn, ipos, out_item);

        let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
        let extra_name = ctx.sess.world.item_list.get(extra).map_or(&[][..], |e| e.name_bytes());
        let formatted = ctx.sess.world.lang.format(
            SS_COMBINE_SUCCEED,
            &[LangArg::Str(cstr_bytes(&mob_name)), LangArg::Str(extra_name)],
        );
        let mut p = 0usize;
        push_b(&mut *ctx.state.msg_buf, &mut p, &formatted);
        push_b(&mut *ctx.state.msg_buf, &mut p, b"(");
        push_i(&mut *ctx.state.msg_buf, &mut p, rnd);
        push_b(&mut *ctx.state.msg_buf, &mut p, b"/");
        push_i(&mut *ctx.state.msg_buf, &mut p, combine);
        push_b(&mut *ctx.state.msg_buf, &mut p, b")");
        let msg = &ctx.state.msg_buf[..p];
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, msg));
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, ipos, b"**combine anct sucess ***");
        send_carry_slot(ctx, sink, conn, ipos);
    } else {
        send_combine_lang_ratio(ctx, sink, conn, NN_COMBINE_FAILED, rnd, combine);
        send_combine_complete(ctx, sink, conn, 2);
        emit_combine_log(b"*** Combine anct fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}

/// Executes `_MSG_CombineItemAgatha` (`_MSG_CombineItemAgatha.cpp`).
pub fn exec_msg_combine_agatha(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_CombineAgatha - item remove or changed.")
    else {
        return;
    };
    let comp = ctx.state.cfg.comp_rates.clone();
    let combine = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.match_combine_agatha_fast(&pkt.items, ctx.sess.world.item_list, &comp)
    } else {
        match_combine_agatha(&pkt.items, ctx.sess.world.item_list, &comp)
    };
    if combine == 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, true, false);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine agatha. ***");
    let rnd = roll_combine_115(ctx);
    let ipos = i32::from(pkt.inven_pos[0]) as usize;

    if rnd <= combine || ctx.state.cfg.local_server {
        let mut out_item = pkt.items[0];
        out_item.effects = pkt.items[1].effects;
        let _ = set_item_sanc(&mut out_item, 7, 0);
        let slot1 = i32::from(pkt.inven_pos[1]) as usize;
        set_carry_only(ctx, conn, ipos, out_item);
        write_carry_and_send(ctx, sink, conn, slot1, dbsrv_core::protocol::types::Item::empty());
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, ipos, b"**combine agatha sucess ***");
        send_carry_slot(ctx, sink, conn, ipos);
    } else {
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_combine_log(b"*** Combine agatha fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}

/// Executes `_MSG_CombineItemAilyn` (`_MSG_CombineItemAilyn.cpp`).
pub fn exec_msg_combine_ailyn(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_CombineAilyn - item remove or changed.")
    else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.coin < 50_000_000 {
        let msg = ctx.sess.world.lang.format(DN_D_COST, &[LangArg::Int(50_000_000)]);
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, &msg));
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let comp = ctx.state.cfg.comp_rates.clone();
    let combine = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.match_combine_ailyn_fast(&pkt.items, ctx.sess.world.item_list, &comp)
    } else {
        match_combine_ailyn(&pkt.items, ctx.sess.world.item_list, &comp)
    };
    if combine == 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 2, false, false);
    ctx.sess.world.mobs[conn].mob.coin -= 50_000_000;
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine ailyn. ***");
    let rnd = roll_combine_115(ctx);

    if rnd <= combine || ctx.state.cfg.local_server {
        // Preserves `_MSG_CombineItemAilyn.cpp:101` `W2Rand() % 1 == 0` RNG draw.
        let _ = ctx.sess.world.rng.next_i32();
        let ipos1 = i32::from(pkt.inven_pos[0]) as usize;
        let ipos2 = i32::from(pkt.inven_pos[1]) as usize;
        let mut out_item = ctx.sess.world.mobs[conn].mob.carry[ipos1];
        out_item.effects = ctx.sess.world.mobs[conn].mob.carry[ipos2].effects;
        let _ = set_item_sanc(&mut out_item, 10, i32::from(pkt.items[3].index) - 2441);
        set_carry_only(ctx, conn, ipos1, out_item);
        write_carry_and_send(ctx, sink, conn, ipos2, dbsrv_core::protocol::types::Item::empty());
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, ipos1, b"*** Combine ailyn sucess ***");
        send_carry_slot(ctx, sink, conn, ipos1);
    } else {
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_combine_log(b"*** Combine ailyn fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}

/// Executes `_MSG_CombineItemTiny` (`_MSG_CombineItemTiny.cpp`).
pub fn exec_msg_combine_tiny(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_Combinetiny - item remove or changed.")
    else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.coin < 100_000_000 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let comp = ctx.state.cfg.comp_rates.clone();
    let combine = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.match_combine_tiny_fast(&pkt.items, ctx.sess.world.item_list, &comp)
    } else {
        match_combine_tiny(&pkt.items, ctx.sess.world.item_list, &comp)
    };
    if combine == 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 2, false, false);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine tiny. ***");
    let rnd = roll_combine_115(ctx);
    let ipos = i32::from(pkt.inven_pos[0]) as usize;

    if rnd <= combine || ctx.state.cfg.local_server {
        let mut out_item = ctx.sess.world.mobs[conn].mob.carry[ipos];
        out_item.effects = pkt.items[1].effects;
        let _ = set_item_sanc(&mut out_item, 7, 0);
        set_carry_only(ctx, conn, ipos, out_item);
        let slot1 = i32::from(pkt.inven_pos[1]) as usize;
        write_carry_and_send(ctx, sink, conn, slot1, dbsrv_core::protocol::types::Item::empty());
        ctx.sess.world.mobs[conn].mob.coin -= 100_000_000;
        let msg = ctx.sess.world.lang.format(
            NN_PROCESSING_COMPLETE,
            &[
                LangArg::Str(cstr_bytes(&ctx.sess.world.mobs[conn].mob.mob_name)),
                LangArg::Str(
                    ctx.sess
                        .world
                        .item_list
                        .get(i32::from(out_item.index))
                        .map_or(&[][..], |e| e.name_bytes()),
                ),
            ],
        );
        ctx.sess.world.with_dispatch(|w| {
            send_etc(w, sink, conn);
            send_client_message(w, sink, conn, &msg);
        });
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, ipos, b"*** Combine tiny sucess ***");
        send_carry_slot(ctx, sink, conn, ipos);
    } else {
        write_carry_and_send(ctx, sink, conn, ipos, dbsrv_core::protocol::types::Item::empty());
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_combine_log(b"*** Combine tiny fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}
