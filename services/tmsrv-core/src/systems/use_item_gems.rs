//! `UseItem_Mithril.cpp` handler: Feijões/Removedor (`Vol 186`), Perdão (`203`), Gemas (`180..=183`),
//! Território (`188`), Prata (`185`), Jóias PvP (`242`), Recuperação (`243`), and Mithril (`235..=238`).

use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_emotion, send_equip, send_etc, send_score};
use crate::entities::soa::{get_empty_affect, set_pk_point};
use crate::items::sanc::{get_item_sanc, set_item_sanc};
use crate::packets::builders::build_create_mob;
use crate::packets::use_item_wire::{
    AFFECT_1H, MsgUseItemWire, NN_CANT_EAT_MORE, NN_CANT_GET_MORE_THAN_2G, NN_CANT_REFINE_MORE, NN_REFINE_SUCCESS,
};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::use_item_mithril::{
    handle_use_item_mithril_bars, log_dest_and_sour_fx, log_dest_err, reject_dest_only_equips,
};
use crate::systems::use_item_refine_a::ref_tier_index;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, recompute_use_score, send_use_item_at,
    send_use_lang,
};
use crate::tables::effects::EF_SANC;
use crate::tables::{MAX_AFFECT, MSG_CREATE_MOB_OPCODE, REF_10, REF_15};

const PVP_JEWEL_IDS: [i16; 8] = [3200, 3201, 3202, 3204, 3205, 3206, 3208, 3209];
const SILVER_BAR_AMOUNTS: [(i16, u32); 6] = [
    (4010, 100_000_000),
    (4011, 1_000_000_000),
    (4026, 1_000_000),
    (4027, 5_000_000),
    (4028, 10_000_000),
    (4029, 50_000_000),
];

#[inline]
fn consume_and_log_pvp_idx(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) {
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let post_idx = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .map_or(0, |it| i32::from(it.index));
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,joia_pvp joia:");
    push_i(lb, &mut lp, post_idx);
    emit_item_log_player(ctx, sink, conn, lp);
}

fn handle_enamel(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    let Some(dest_copy) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    )
    .copied() else {
        log_dest_err(ctx, sink, pkt.dest_type, pkt.dest_pos);
        return true;
    };
    if pkt.dest_type != 0 || pkt.dest_pos <= 0 || pkt.dest_pos >= 6 {
        return reject_dest_only_equips(ctx, sink, conn, pkt);
    }
    let sanc = get_item_sanc(&dest_copy);
    if sanc < 1 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let color = i32::from(sour.index) - 3407;
    let painted = if let Some(d) = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    ) {
        let mut applied = false;
        for ef in &mut d.effects {
            let can_slot = if color == 10 {
                ef.effect == 0 || (116..=125).contains(&ef.effect)
            } else {
                ef.effect == 0 || ef.effect == EF_SANC || (116..=125).contains(&ef.effect)
            };
            if can_slot {
                ef.effect = if color == 10 { EF_SANC } else { (116 + color) as u8 };
                applied = true;
                break;
            }
        }
        applied
    } else {
        false
    };
    if !painted {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    send_use_lang(ctx, sink, conn, NN_REFINE_SUCCESS);
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    log_dest_and_sour_fx(ctx, sink, conn, b"useitem,paint success ", dest_copy.index, sanc, sour);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    ctx.sess.world.with_dispatch(|w| send_equip(w, sink, conn, 0));
    send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    true
}

fn handle_elemental_gem(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    let Some(dest_copy) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    )
    .copied() else {
        log_dest_err(ctx, sink, pkt.dest_type, pkt.dest_pos);
        return true;
    };
    if pkt.dest_type != 0 || pkt.dest_pos <= 0 || pkt.dest_pos >= 8 {
        return reject_dest_only_equips(ctx, sink, conn, pkt);
    }
    let gem = vol - 180;
    let sanc = get_item_sanc(&dest_copy);
    let mut item_id = i32::from(dest_copy.index);
    let grade = ctx.sess.world.item_list.get(item_id).map_or(0, |e| i32::from(e.grade));
    if sanc < REF_10 && grade < 5 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if (5..=8).contains(&grade) {
        item_id += (5 + gem) - grade;
    }
    if let Some(d) = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    ) {
        d.index = item_id as i16;
        if (REF_10..=REF_15).contains(&sanc) {
            set_item_sanc(d, ref_tier_index(sanc), gem);
        }
    }
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    log_dest_and_sour_fx(
        ctx,
        sink,
        conn,
        b"useitem,change jewel success ",
        item_id as i16,
        sanc,
        sour,
    );
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    true
}

fn handle_pvp_jewel(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    let slot = if ctx.sess.world.use_soa
        && let Some(es) = ctx.use_soa.as_deref()
    {
        es.find_empty_affect(conn, 8)
    } else {
        get_empty_affect(&ctx.sess.world.mobs[conn], 8)
    };
    let joia = PVP_JEWEL_IDS.iter().position(|&id| id == sour.index).unwrap_or(0) as u32;
    if slot == -1 {
        send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let su = slot as usize;
    let bit = 1u16 << joia;
    {
        let a = &mut ctx.sess.world.mobs[conn].affect[su];
        if a.kind != 8 {
            a.kind = 8;
            a.value = bit;
            a.level = 0;
        } else if (a.value & bit) == 0 {
            a.value |= bit;
        }
        a.time = AFFECT_1H as u32;
    }
    if ctx.sess.world.use_soa
        && let Some(es) = ctx.use_soa.as_deref_mut()
    {
        es.update_affect(conn, su, 8);
    }
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    consume_and_log_pvp_idx(ctx, sink, conn, pkt, amount);
    true
}

/// Handles `UseItem_Mithril.cpp` (Feijões, Perdão, Gemas `180..=183`, Território, Prata, Jóias PvP, Recuperação, Mithril `235..=238`).
pub fn handle_use_item_gems_and_mithril(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    let Some(sour) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .copied() else {
        return true;
    };

    if vol == 186 {
        return handle_enamel(ctx, sink, conn, pkt, &sour, amount);
    }
    if vol == 203 {
        set_pk_point(ctx.sess.world.mobs, conn, 150);
        let (px, py) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let (cm, _) = build_create_mob(
            ctx.sess.world.mobs,
            conn,
            ctx.sess.world.state.current_time,
            ctx.sess.world.state.br_state,
        );
        let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
        ctx.sess.world.with_dispatch(|w| {
            grid_multicast_pos(w, sink, px, py, &mut raw, 0);
            send_emotion(w, sink, conn, 14, 3);
        });
        let mut lp = 0usize;
        push_b(&mut *ctx.log_buf, &mut lp, b"useitem,perdao new cp 75");
        emit_item_log_player(ctx, sink, conn, lp);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        return true;
    }
    if (180..=183).contains(&vol) {
        return handle_elemental_gem(ctx, sink, conn, pkt, &sour, vol, amount);
    }
    if vol == 188 {
        let territorio = i32::from(sour.index) - 4111;
        let cm = ctx.sess.world.mobs[conn].extra.class_master;
        let bad = if territorio <= 1 {
            cm != CLASS_MASTER_ARCH && cm != CLASS_MASTER_MORTAL
        } else {
            cm != CLASS_MASTER_CELESTIAL && cm != CLASS_MASTER_SCELESTIAL && cm != CLASS_MASTER_CELESTIAL_CS
        };
        if bad {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        let (bx, by) = match territorio {
            0 => (3639, 3639),
            1 => (3782, 3527),
            _ => (3911, 3655),
        };
        let r1 = i32::from(ctx.sess.world.rng.next_u16() % 5);
        let r2 = i32::from(ctx.sess.world.rng.next_u16() % 5);
        sink.on_do_teleport(conn, bx + r1 - 3, by + r2 - 3);
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,territorio ticket used ");
        push_i(lb, &mut lp, territorio);
        emit_item_log_player(ctx, sink, conn, lp);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        return true;
    }
    if vol == 185 {
        let gold = SILVER_BAR_AMOUNTS
            .iter()
            .find(|&&(id, _)| id == sour.index)
            .map_or(0, |&(_, g)| g);
        let f_gold = (ctx.sess.world.mobs[conn].mob.coin as u32).wrapping_add(gold);
        if f_gold > 2_000_000_000 {
            send_use_lang(ctx, sink, conn, NN_CANT_GET_MORE_THAN_2G);
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        ctx.sess.world.mobs[conn].mob.coin = f_gold as i32;
        ctx.sess.world.with_dispatch(|w| {
            send_etc(w, sink, conn);
            send_emotion(w, sink, conn, 14, 3);
        });
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,silver coin used V:");
        push_i(lb, &mut lp, gold as i32);
        push_b(lb, &mut lp, b" fV:");
        push_i(lb, &mut lp, f_gold as i32);
        emit_item_log_player(ctx, sink, conn, lp);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        return true;
    }
    if vol == 242 {
        return handle_pvp_jewel(ctx, sink, conn, pkt, &sour, amount);
    }
    if vol == 243 {
        if sour.index == 3203 {
            let cleared = if ctx.sess.world.use_soa
                && let Some(es) = ctx.use_soa.as_deref_mut()
            {
                es.clear_recovery_affects(conn, &mut ctx.sess.world.mobs[conn].affect)
            } else {
                let mut any = false;
                for a in &mut ctx.sess.world.mobs[conn].affect[..MAX_AFFECT] {
                    if matches!(a.kind, 1 | 3 | 5 | 7 | 10 | 12 | 20 | 32) {
                        a.kind = 0;
                        any = true;
                    }
                }
                any
            };
            if cleared {
                recompute_use_score(ctx, conn);
                ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            }
        }
        consume_and_log_pvp_idx(ctx, sink, conn, pkt, amount);
        return true;
    }
    handle_use_item_mithril_bars(ctx, sink, conn, pkt, vol, amount)
}
