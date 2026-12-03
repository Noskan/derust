//! Safe Rust port of `_MSG_CombineItemOdin` (`_MSG_CombineItemOdin.cpp`, 11 recipes + fallthrough).

use dbsrv_core::protocol::types::Item;

use crate::combine::match_combine_odin;
use crate::dispatch::broadcast::send_notice;
use crate::dispatch::unicast::send_item;
use crate::items::ability::get_item_ability;
use crate::items::sanc::{get_item_gem, get_item_sanc, set_item_sanc};
use crate::packets::combine_wire::MsgCombineItemWire;
use crate::systems::combine_state::{
    CombineContext, CombineHandlerSink, NN_CANT_REFINE_MORE, NN_COMBINE_FAILED, NN_PROCESSING_COMPLETE,
    SS_COMBIN_12SUCC, consume_combine_slots, emit_combine_log, log_combine_inputs, log_combine_success_item,
    roll_combine_115, send_carry_slot, send_combine_complete, send_combine_lang, set_carry_only,
    validate_combine_inputs, write_carry_and_send,
};
use crate::systems::item_handlers_state::push_b;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::effects::{EF_ITEMLEVEL, EF_MOBTYPE};
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_COMBINE, REF_10, REF_11, REF_12, REF_13, REF_14, REF_15};

#[inline]
fn fail_odin(ctx: &mut CombineContext<'_, '_, '_>, sink: &mut dyn CombineHandlerSink, conn: usize) {
    send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
    send_combine_complete(ctx, sink, conn, 2);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_combine_log(b"*** Combine odin fail ***", cstr_bytes(&acc), ip, true, sink);
}

#[inline]
fn finish_odin_carry_success(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pos: usize,
    out: Item,
) {
    set_carry_only(ctx, conn, pos, out);
    send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
    send_combine_complete(ctx, sink, conn, 1);
    log_combine_success_item(ctx, sink, conn, pos, b"*** Combine odin sucess ***");
    send_carry_slot(ctx, sink, conn, pos);
}

fn check_odin_elemental_stones(items: &[Item; MAX_COMBINE]) -> bool {
    let has = |id: i16| items[3..7].iter().any(|it| it.index == id);
    let (agua, terra, sol, vento) = (has(5334), has(5335), has(5336), has(5337));
    !((agua && !(terra && sol && vento))
        || (terra && !(agua && sol && vento))
        || (sol && !(agua && terra && vento))
        || (vento && !(agua && terra && sol)))
}

#[inline]
fn odin_sanc12_rate_and_protect(ctx: &CombineContext<'_, '_, '_>, items: &[Item; MAX_COMBINE]) -> (i32, i32) {
    let cfg = &ctx.state.cfg.comp_rates.item_sanc_rate_12;
    let mut rate = 1i32;
    let mut protect = 0i32;
    for it in items {
        if (5334..=5337).contains(&it.index) {
            rate += cfg[0];
        }
        if it.index == 4043 {
            protect += 1;
        }
        if it.index == 3338 {
            let s = get_item_sanc(it);
            if (0..=10).contains(&s) {
                rate += cfg[(s + 1) as usize];
            }
        }
    }
    (rate, protect)
}

fn exec_odin_sanc12(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pkt: &MsgCombineItemWire,
    rnd: i32,
) {
    let (mut rate, protect) = odin_sanc12_rate_and_protect(ctx, &pkt.items);
    let sanc2 = get_item_sanc(&pkt.items[2]);
    if sanc2 <= REF_10 || sanc2 >= REF_15 {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let minus = &ctx.state.cfg.comp_rates.item_sanc_rate_12_minus;
    if sanc2 == REF_12 {
        rate -= minus[0];
    } else if sanc2 == REF_13 {
        rate -= minus[1];
    } else if sanc2 == REF_14 {
        rate -= minus[2];
    } else if sanc2 == REF_15 {
        rate -= minus[3];
    }

    let pos2 = i32::from(pkt.inven_pos[2]) as usize;
    let gem = get_item_gem(&pkt.items[2]);

    if rate >= rnd || ctx.state.cfg.local_server {
        let mut out = pkt.items[2];
        let new_sanc = match sanc2 {
            REF_11 => 12,
            REF_12 => 13,
            REF_13 => 14,
            REF_14 => 15,
            _ => 0,
        };
        if new_sanc != 0 {
            let _ = set_item_sanc(&mut out, new_sanc, gem);
        }
        set_carry_only(ctx, conn, pos2, out);
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, pos2, b"*** Combine odin sucess ***");
        send_carry_slot(ctx, sink, conn, pos2);
        if let Some(raw) = ctx.sess.world.lang.get_raw(SS_COMBIN_12SUCC) {
            let msg = raw.to_vec();
            ctx.sess.world.with_dispatch(|w| send_notice(w, sink, &msg));
        }
        return;
    }

    let list = ctx.sess.world.item_list;
    let n_pos = list.get(i32::from(pkt.items[2].index)).map_or(0, |e| e.pos);
    let mut volta_ref = true;
    if rate <= 9 && get_item_ability(&pkt.items[2], EF_MOBTYPE, list) == 1 && n_pos != 128 {
        // Preserves `_MSG_CombineItemOdin.cpp:283` `W2Rand() % 1 == 0` RNG draw.
        let _ = ctx.sess.world.rng.next_i32();
        volta_ref = false;
        if protect == 2 {
            let mut out = pkt.items[2];
            out.effects[0].effect = EF_ITEMLEVEL;
            match n_pos {
                4 => {
                    out.index = 3022;
                    out.effects[0].value = 10;
                }
                8 => {
                    out.index = 3023;
                    out.effects[0].value = 10;
                }
                16 => {
                    out.index = 3024;
                    out.effects[0].value = 10;
                }
                32 => {
                    out.index = 3025;
                    out.effects[0].value = 10;
                }
                _ => {
                    out.index = 3026;
                    out.effects[0].value = 11;
                }
            }
            write_carry_and_send(ctx, sink, conn, pos2, out);
        } else {
            write_carry_and_send(ctx, sink, conn, pos2, Item::empty());
        }
    }
    if volta_ref {
        let mut out = pkt.items[2];
        match sanc2 {
            REF_11 => {
                let _ = set_item_sanc(&mut out, 10, gem);
            }
            REF_12 => {
                let _ = set_item_sanc(&mut out, 11, gem);
            }
            REF_13 => {
                let _ = set_item_sanc(&mut out, 12, gem);
            }
            REF_14 => {
                let _ = set_item_sanc(&mut out, 13, gem);
            }
            _ => {}
        }
        write_carry_and_send(ctx, sink, conn, pos2, out);
    }
    fail_odin(ctx, sink, conn);
}

fn exec_odin_cape11(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pos0: usize,
    rnd: i32,
) {
    let rate11 = ctx.state.cfg.comp_rates.odin_rate[11];
    if rnd > rate11 && !ctx.state.cfg.local_server {
        fail_odin(ctx, sink, conn);
        return;
    }
    let eq15 = &mut ctx.sess.world.mobs[conn].mob.equip[15];
    let sanc = get_item_sanc(eq15);
    if sanc == 0 {
        let mut updated = false;
        for ef in &mut eq15.effects {
            let c = ef.effect;
            let blocked = c != 0 && c != 43 && !(116..=125).contains(&c);
            if !blocked {
                ef.effect = 43;
                ef.value = 0;
                updated = true;
                break;
            }
        }
        if !updated {
            send_combine_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
            return;
        }
    }
    let _ = set_item_sanc(eq15, sanc + 1, 0);
    let eq_copy = *eq15;
    send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
    send_combine_complete(ctx, sink, conn, 1);
    log_combine_success_item(ctx, sink, conn, pos0, b"*** Combine odin sucess ***");
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 15, &eq_copy));
}

/// Executes `_MSG_CombineItemOdin` (`_MSG_CombineItemOdin.cpp`).
pub fn exec_msg_combine_odin(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_CombineOdin - item remove or changed.")
    else {
        return;
    };
    let list = ctx.sess.world.item_list;
    let combine = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.match_combine_odin_fast(&pkt.items, list)
    } else {
        match_combine_odin(&pkt.items, list)
    };

    if combine == 2 && !check_odin_elemental_stones(&pkt.items) {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    if combine == 2
        && (get_item_sanc(&pkt.items[2]) >= REF_15 || get_item_ability(&pkt.items[2], EF_MOBTYPE, list) == 3)
    {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let mob = &ctx.sess.world.mobs[conn];
    if combine == 4
        && (mob.mob.current_score.level != 39
            || mob.extra.celestial_quests[0] == 1
            || mob.extra.class_master != CLASS_MASTER_CELESTIAL)
    {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    if combine == 11
        && (mob.extra.class_master == CLASS_MASTER_MORTAL
            || mob.extra.class_master == CLASS_MASTER_ARCH
            || get_item_sanc(&mob.mob.equip[15]) >= 9)
    {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, true);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine odin. ***");
    let rnd = roll_combine_115(ctx);
    let pos0 = i32::from(pkt.inven_pos[0]) as usize;

    match combine {
        1 => {
            let pos1 = i32::from(pkt.inven_pos[1]) as usize;
            if rnd <= ctx.state.cfg.comp_rates.odin_rate[1] || ctx.state.cfg.local_server {
                let mut out = pkt.items[1];
                out.index = ctx
                    .sess
                    .world
                    .item_list
                    .get(i32::from(pkt.items[0].index))
                    .map_or(0, |e| e.extra);
                let _ = set_item_sanc(&mut out, 0, 0);
                set_carry_only(ctx, conn, pos1, out);
                if let Some(raw) = ctx.sess.world.lang.get_raw(SS_COMBIN_12SUCC) {
                    let msg = raw.to_vec();
                    ctx.sess.world.with_dispatch(|w| send_notice(w, sink, &msg));
                }
                send_combine_complete(ctx, sink, conn, 1);
                log_combine_success_item(ctx, sink, conn, pos1, b"*** Combine odin sucess ***");
                send_carry_slot(ctx, sink, conn, pos1);
            } else {
                write_carry_and_send(ctx, sink, conn, pos1, pkt.items[1]);
                fail_odin(ctx, sink, conn);
            }
        }
        2 => exec_odin_sanc12(ctx, sink, conn, &pkt, rnd),
        3 | 5..=10 => {
            if rnd <= ctx.state.cfg.comp_rates.odin_rate[combine as usize] || ctx.state.cfg.local_server {
                let mut out = ctx.sess.world.mobs[conn].mob.carry[pos0];
                out.index = match combine {
                    3 => 5134,
                    5 => 3020,
                    6..=9 => (5334 + (combine - 6)) as i16,
                    _ => 4032,
                };
                finish_odin_carry_success(ctx, sink, conn, pos0, out);
            } else {
                fail_odin(ctx, sink, conn);
            }
        }
        4 => {
            if rnd <= ctx.state.cfg.comp_rates.odin_rate[4] || ctx.state.cfg.local_server {
                send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
                send_combine_complete(ctx, sink, conn, 1);
                let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
                let ip = ctx.sess.world.users[conn].ip;
                let mut p = 0usize;
                push_b(&mut *ctx.state.msg_buf, &mut p, b"destrave,mobname:");
                push_b(&mut *ctx.state.msg_buf, &mut p, cstr_bytes(&mob_name));
                push_b(&mut *ctx.state.msg_buf, &mut p, b" lv:40");
                emit_combine_log(&ctx.state.msg_buf[..p], b"*** Combine odin sucess ***", ip, true, sink);
                ctx.sess.world.mobs[conn].extra.celestial_quests[0] = 1;
            } else {
                fail_odin(ctx, sink, conn);
            }
        }
        11 => exec_odin_cape11(ctx, sink, conn, pos0, rnd),
        _ => fail_odin(ctx, sink, conn),
    }
}
