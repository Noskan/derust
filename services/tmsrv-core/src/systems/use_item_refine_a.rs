//! Refine & potion handlers part A (`Vol 1` HP/MP + `Vol 4/5` sealed/celestial/arch-stone/earring refine).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_emotion, send_score, send_set_hp_mp};
use crate::items::sanc::{get_item_sanc, set_item_sanc};
use crate::packets::use_item_wire::{
    CELESTIAL_RATE, MsgUseItemWire, NN_CANT_REFINE_MORE, NN_FAIL_TO_REFINE, NN_REFINE_SUCCESS,
};
use crate::systems::item_handlers_state::{get_item_pointer_mut, push_b, push_i};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, ensure_refine_slot, recompute_use_score,
    send_use_item_at, send_use_lang,
};
use crate::tables::effects::{EF_HP, EF_MP};
use crate::tables::{REF_10, REF_11, REF_12, REF_13, REF_14, REF_15};

#[inline]
pub(crate) fn ref_tier_index(sanc: i32) -> i32 {
    if sanc == REF_10 {
        10
    } else if sanc == REF_11 {
        11
    } else if sanc == REF_12 {
        12
    } else if sanc == REF_13 {
        13
    } else if sanc == REF_14 {
        14
    } else if sanc == REF_15 {
        15
    } else {
        sanc
    }
}

#[inline]
pub(crate) fn fail_emotion(ctx: &mut UseItemContext<'_, '_, '_>, sink: &mut dyn UseItemSink, conn: usize) {
    let emo = if (ctx.sess.world.mobs[conn].mob.equip[0].index / 10) != 0 {
        15
    } else {
        20
    };
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, emo, 0));
}

pub(crate) fn log_refine_effects(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    ok: bool,
    idx: i16,
    sanc: i32,
    eff_item: &Item,
) {
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(
        lb,
        &mut lp,
        if ok {
            b"useitem,refine success "
        } else {
            b"useitem,refine fail "
        },
    );
    push_i(lb, &mut lp, i32::from(idx));
    push_b(lb, &mut lp, b"+");
    push_i(lb, &mut lp, sanc);
    push_b(lb, &mut lp, b" - (");
    push_i(lb, &mut lp, i32::from(eff_item.effects[0].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(eff_item.effects[1].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(eff_item.effects[2].effect));
    push_b(lb, &mut lp, b")");
    emit_item_log_player(ctx, sink, conn, lp);
}

pub(crate) fn handle_vol1_potion(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    let hp = crate::systems::use_item_state::item_ability(ctx, sour, EF_HP);
    let mp = crate::systems::use_item_state::item_ability(ctx, sour, EF_MP);
    let last_t = ctx.sess.session.ext[conn].potion_time;
    if last_t != 0 {
        let elapsed = ctx.cfg.current_tick_ms.wrapping_sub(last_t as u32) as i32;
        if elapsed < ctx.cfg.potion_delay_ms {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
    }
    ctx.sess.session.ext[conn].potion_time = ctx.cfg.current_tick_ms as i32;

    if hp != 0 && ctx.sess.world.mobs[conn].mob.current_score.hp > 0 {
        let max_hp = ctx.sess.world.mobs[conn].mob.current_score.max_hp;
        ctx.sess.world.users[conn].req_hp = (ctx.sess.world.users[conn].req_hp + hp).min(max_hp);
    }
    if mp != 0 {
        let max_mp = ctx.sess.world.mobs[conn].mob.current_score.max_mp;
        ctx.sess.world.users[conn].req_mp = (ctx.sess.world.users[conn].req_mp + mp).min(max_mp);
    }
    ctx.sess.world.users[conn].unk_2688 = 1;
    ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn refine_sealed_or_celestial(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
    sealed_carry: bool,
) -> bool {
    let Some(dest_copy) = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    )
    .map(|d| *d) else {
        return true;
    };
    let sanc = get_item_sanc(&dest_copy);
    if (sealed_carry && sanc >= 9) || (!sealed_carry && sanc >= REF_15) || (sanc >= 6 && vol == 4) {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if sanc == 0
        && let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        )
        && !ensure_refine_slot(d)
    {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let mut rd = i32::from(ctx.sess.world.rng.next_u16() % 115);
    if rd > 100 {
        rd -= 15;
    }
    let rf = if sealed_carry { sanc } else { ref_tier_index(sanc) };
    let chance = CELESTIAL_RATE.get(rf.max(0) as usize).copied().unwrap_or(0);
    if rd <= chance {
        send_use_lang(ctx, sink, conn, NN_REFINE_SUCCESS);
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            set_item_sanc(d, rf + 1, 0);
        }
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        log_refine_effects(ctx, sink, conn, true, dest_copy.index, sanc, sour);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    } else {
        send_use_lang(ctx, sink, conn, NN_FAIL_TO_REFINE);
        log_refine_effects(ctx, sink, conn, false, dest_copy.index, sanc, sour);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            if sealed_carry {
                *d = Item::empty();
            } else {
                set_item_sanc(d, 0, 0);
            }
        }
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        fail_emotion(ctx, sink, conn);
    }
    true
}

#[inline]
fn pick_stone(rd: i32, t1: i32, t2: i32, t3: i32, t4: i32, base: i16) -> i16 {
    if rd < t1 {
        base
    } else if rd < t2 {
        base + 1
    } else if rd < t3 {
        base + 2
    } else if rd < t4 {
        base + 3
    } else {
        1744
    }
}

#[inline]
fn next_arch_stone(dest_idx: i16, rd: i32) -> (i16, i32) {
    match dest_idx {
        1752 => (pick_stone(rd, 56, 80, 90, 93, 1744), 93),
        1753 => (pick_stone(rd, 21, 76, 86, 90, 1744), 90),
        1754 => (pick_stone(rd, 3, 21, 76, 85, 1744), 85),
        1755 => (pick_stone(rd, 3, 10, 25, 80, 1744), 80),
        1756 => (pick_stone(rd, 50, 62, 68, 70, 1748), 70),
        1757 => (pick_stone(rd, 9, 59, 63, 65, 1748), 65),
        1758 => (pick_stone(rd, 2, 8, 58, 62, 1748), 62),
        _ => (pick_stone(rd, 2, 5, 10, 60, 1748), 60),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn refine_arch_stone(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
    dest_idx: i16,
    sanc: i32,
) -> bool {
    let mut rd = i32::from(ctx.sess.world.rng.next_u16() % 115);
    if rd > 100 {
        rd -= 15;
    }
    let (next_stone, rate) = next_arch_stone(dest_idx, rd);
    if rd <= rate {
        send_use_lang(ctx, sink, conn, NN_REFINE_SUCCESS);
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            d.index = next_stone;
        }
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        log_refine_effects(ctx, sink, conn, true, next_stone, sanc, sour);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    } else {
        send_use_lang(ctx, sink, conn, NN_FAIL_TO_REFINE);
        log_refine_effects(ctx, sink, conn, false, dest_idx, sanc, sour);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            set_item_sanc(d, 0, 0);
        }
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        fail_emotion(ctx, sink, conn);
    }
    true
}

pub(crate) fn refine_earring_plus10(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
    sanc: i32,
) -> bool {
    let rd = ctx.sess.world.rng.next_u16() % 100;
    let rf = ref_tier_index(sanc);
    let dest_before = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    )
    .map_or_else(Item::empty, |d| *d);
    if rd <= 15 {
        send_use_lang(ctx, sink, conn, NN_REFINE_SUCCESS);
        let after = if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            set_item_sanc(d, rf + 1, 0);
            *d
        } else {
            dest_before
        };
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        log_refine_effects(ctx, sink, conn, true, after.index, sanc, &after);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    } else {
        send_use_lang(ctx, sink, conn, NN_FAIL_TO_REFINE);
        log_refine_effects(ctx, sink, conn, false, dest_before.index, sanc, &dest_before);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            *d = Item::empty();
        }
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        fail_emotion(ctx, sink, conn);
    }
    true
}
