//! Refine & potion handlers part C (`Pilula Orc`, `Poeira Fada`, `Olho Crescente`, `LE`, `Kappa`).

use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

use crate::dispatch::unicast::{send_emotion, send_etc, send_score};
use crate::entities::progression::check_get_level;
use crate::entities::soa::get_empty_affect;
use crate::loaders::language::LangArg;
use crate::packets::use_item_wire::{
    MsgUseItemWire, NN_CANT_REFINE_MORE, NN_FAIL_TO_LEVEL_UP, NN_FAIL_TO_REFINE, NN_LEVEL_UP, NN_ONLY_LEVEL1_ARMOR,
    NN_REFINE_SUCCESS, NS_GETEXP,
};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::use_item_refine_a::fail_emotion;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, emit_item_log_sys, recompute_use_score,
    send_use_fmt, send_use_item_at, send_use_lang, send_use_raw_msg,
};
use crate::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{MAX_CLEVEL, MAX_LEVEL};

fn handle_fairy_and_eye(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    if vol == 7 {
        let m = &mut ctx.sess.world.mobs[conn];
        let level = i32::from(m.mob.base_score.level);
        let is_low = m.extra.class_master == CLASS_MASTER_MORTAL || m.extra.class_master == CLASS_MASTER_ARCH;
        let max_lv = if is_low { MAX_LEVEL } else { MAX_CLEVEL };
        if level >= max_lv || level < 0 || !ctx.sess.world.rng.next_u16().is_multiple_of(2) {
            fail_emotion(ctx, sink, conn);
            send_use_lang(ctx, sink, conn, NN_FAIL_TO_LEVEL_UP);
        } else {
            let next = if is_low {
                NEXT_LEVEL[level as usize + 1]
            } else {
                NEXT_LEVEL_CELESTIAL[level as usize + 1]
            };
            ctx.sess.world.mobs[conn].mob.exp = next;
            let use_soa = ctx.sess.world.use_soa;
            let list = ctx.sess.world.item_list;
            let lv_ret = check_get_level(
                &mut ctx.sess.world.mobs[conn],
                conn,
                ctx.sess.world.users,
                &[],
                list,
                use_soa,
            );
            if lv_ret != 0 {
                send_use_raw_msg(ctx, sink, conn, b"*** Level UP !!! ***");
                let cm = ctx.sess.world.mobs[conn].extra.class_master;
                ctx.sess.world.with_dispatch(|w| {
                    send_emotion(w, sink, conn, 14, 3);
                    send_score(w, sink, conn);
                    send_etc(w, sink, conn);
                    if cm == CLASS_MASTER_MORTAL {
                        sink.on_do_item_level(conn);
                    }
                });
            }
        }
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        let lv = i32::from(ctx.sess.world.mobs[conn].mob.base_score.level);
        let cm = i32::from(ctx.sess.world.mobs[conn].extra.class_master);
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,poeira_de_fada classmaster:");
        push_i(lb, &mut lp, cm);
        push_b(lb, &mut lp, b" level:");
        push_i(lb, &mut lp, lv);
        emit_item_log_player(ctx, sink, conn, lp);
        return true;
    }

    if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_MORTAL {
        return true;
    }
    ctx.sess.world.mobs[conn].mob.exp += 2500;
    send_use_fmt(ctx, sink, conn, NS_GETEXP, &[LangArg::Int(2500)]);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    let use_soa = ctx.sess.world.use_soa;
    let list = ctx.sess.world.item_list;
    let lv_ret = check_get_level(
        &mut ctx.sess.world.mobs[conn],
        conn,
        ctx.sess.world.users,
        &[],
        list,
        use_soa,
    );
    if lv_ret == 4 {
        let is_mortal = ctx.sess.world.mobs[conn].extra.class_master == CLASS_MASTER_MORTAL;
        sink.on_set_circlet_sub_god(conn);
        send_use_lang(ctx, sink, conn, NN_LEVEL_UP);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        if is_mortal {
            sink.on_do_item_level(conn);
        }
    }
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let lv = i32::from(ctx.sess.world.mobs[conn].mob.base_score.level);
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,olho_crescente level:");
    push_i(lb, &mut lp, lv);
    push_b(lb, &mut lp, b" exp recebida:2500");
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

fn handle_le_and_kappa(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    if vol == 9 {
        let Some(dest_copy) = get_item_pointer(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        )
        .copied() else {
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"err,use item fail dest ");
            push_i(lb, &mut lp, pkt.dest_type);
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, pkt.dest_pos);
            emit_item_log_sys(sink, lb, lp);
            return true;
        };
        let kind = i32::from(sour.index) - 575;
        if !(0..4).contains(&kind) {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        let n_unique = ctx
            .sess
            .world
            .item_list
            .get(i32::from(dest_copy.index))
            .map_or(0, |e| e.unique);
        let utype = match n_unique {
            5 | 14 | 24 | 34 => 0,
            6 | 15 | 25 | 35 => 1,
            7 | 16 | 26 | 36 => 2,
            8 | 17 | 27 | 37 | 10 | 20 | 30 | 40 => 3,
            _ => -1,
        };
        if n_unique == -1 || utype != kind {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            send_use_lang(ctx, sink, conn, NN_ONLY_LEVEL1_ARMOR + kind);
            return true;
        }
        let grade = ctx
            .sess
            .world
            .item_list
            .get(i32::from(dest_copy.index))
            .map_or(0, |e| e.grade);
        if !(1..4).contains(&grade) {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
            return true;
        }
        let rd = i32::from(ctx.sess.world.rng.next_u16() % 100);
        if rd <= 50 {
            let extra = ctx
                .sess
                .world
                .item_list
                .get(i32::from(dest_copy.index))
                .map_or(0, |e| e.extra);
            if let Some(d) = get_item_pointer_mut(
                ctx.sess.world.mobs,
                ctx.sess.world.users,
                conn,
                pkt.dest_type,
                pkt.dest_pos,
            ) {
                d.index = extra;
            }
            send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            ctx.sess.world.with_dispatch(|w| {
                send_score(w, sink, conn);
                send_emotion(w, sink, conn, 14, 0);
            });
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,regendary success ");
            push_i(lb, &mut lp, i32::from(extra));
            push_b(lb, &mut lp, b" - (");
            push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
            push_b(lb, &mut lp, b")");
            emit_item_log_player(ctx, sink, conn, lp);
            let mut msg = [0u8; 256];
            let base = ctx.sess.world.lang.get_raw(NN_REFINE_SUCCESS).unwrap_or(b"");
            let mut mp = 0usize;
            push_b(&mut msg, &mut mp, base);
            push_b(&mut msg, &mut mp, b"(");
            push_i(&mut msg, &mut mp, rd);
            push_b(&mut msg, &mut mp, b"/50)");
            send_use_raw_msg(ctx, sink, conn, &msg[..mp]);
        } else {
            fail_emotion(ctx, sink, conn);
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,regendary fail ");
            push_i(lb, &mut lp, i32::from(dest_copy.index));
            push_b(lb, &mut lp, b" - (");
            push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
            push_b(lb, &mut lp, b")");
            emit_item_log_player(ctx, sink, conn, lp);
            let mut msg = [0u8; 256];
            let base = ctx.sess.world.lang.get_raw(NN_FAIL_TO_REFINE).unwrap_or(b"");
            let mut mp = 0usize;
            push_b(&mut msg, &mut mp, base);
            push_b(&mut msg, &mut mp, b"(");
            push_i(&mut msg, &mut mp, rd);
            push_b(&mut msg, &mut mp, b"/50)");
            send_use_raw_msg(ctx, sink, conn, &msg[..mp]);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        }
        return true;
    }

    let (val, tempo) = match sour.index {
        787 => (1u8, 80u32),
        1764 => (2, 80),
        1765 => (3, 80),
        3312 => (3, 450),
        3311 => (2, 450),
        3310 => (1, 225),
        3321 => (3, 9000),
        3320 => (2, 9000),
        3319 => (1, 9000),
        _ => (0, 80),
    };
    let mut slot = -1i32;
    for (i, a) in ctx.sess.world.mobs[conn].affect.iter().enumerate() {
        if a.kind == 4 && a.level == val {
            slot = i as i32;
            break;
        }
    }
    if slot == -1 {
        slot = if ctx.sess.world.use_soa
            && let Some(es) = ctx.use_soa.as_deref()
        {
            es.find_empty_affect(conn, 0)
        } else {
            get_empty_affect(&ctx.sess.world.mobs[conn], 0)
        };
    }
    if slot != -1 {
        let su = slot as usize;
        let a = &mut ctx.sess.world.mobs[conn].affect[su];
        a.kind = 4;
        a.value = 0;
        a.level = val;
        a.time = tempo;
        if ctx.sess.world.use_soa
            && let Some(es) = ctx.use_soa.as_deref_mut()
        {
            es.update_affect(conn, su, 4);
        }
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    }
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,po\xc3\xa7\xc3\xa3o_kappa affectslot:");
    push_i(lb, &mut lp, slot);
    push_b(lb, &mut lp, b" value:");
    push_i(lb, &mut lp, i32::from(val));
    push_b(lb, &mut lp, b" time:");
    push_i(lb, &mut lp, tempo as i32);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

pub(crate) fn handle_use_item_refine_c(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    match vol {
        6 => {
            if ctx.sess.world.mobs[conn].extra.mortal_quests[3] != 0 {
                return true;
            }
            ctx.sess.world.mobs[conn].mob.skill_bonus += 9;
            ctx.sess.world.mobs[conn].extra.mortal_quests[3] = 1;
            ctx.sess.world.with_dispatch(|w| {
                send_emotion(w, sink, conn, 14, 3);
                send_etc(w, sink, conn);
            });
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,pilula_orc quest complete.");
            emit_item_log_player(ctx, sink, conn, lp);
            true
        }
        7 | 8 => handle_fairy_and_eye(ctx, sink, conn, pkt, vol, amount),
        9 | 10 | 52 | 53 | 55 | 56 | 57 | 200 | 201 | 202 => {
            handle_le_and_kappa(ctx, sink, conn, pkt, sour, vol, amount)
        }
        _ => false,
    }
}
