//! `Vol 235..=238` Mithril bar upgrade engine (`Dano`, `Magia`, `Defesa`, `Crítico`) (`UseItem_Mithril.cpp:642-1180`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_emotion, send_score};
use crate::items::sanc::get_item_sanc;
use crate::packets::use_item_wire::{MsgUseItemWire, NN_ONLY_TO_EQUIPS};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::use_item_refine_a::fail_emotion;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, emit_item_log_sys, item_ability,
    item_ability_nosanc, recompute_use_score, send_use_item_at, send_use_lang,
};
use crate::tables::REF_10;
use crate::tables::effects::{
    EF_AC, EF_ACADD2, EF_CRITICAL, EF_CRITICAL2, EF_DAMAGE, EF_DAMAGE2, EF_MAGIC, EF_MAGICADD, EF_MOBTYPE,
};

#[derive(Clone, Copy)]
struct MithrilSpec {
    primary: u8,
    alt: u8,
    target_effect: Option<u8>,
    armor_min: i32,
    armor_max: i32,
    armor_step: i32,
    weapon_min: i32,
    weapon_max: i32,
    weapon_step: i32,
    rate: i32,
    max_dest_pos: i32,
    reject_cythera: bool,
    fail_strict_gt: bool,
    crit_gloves_zero_cap: bool,
}

const SPEC_DAMAGE: MithrilSpec = MithrilSpec {
    primary: EF_DAMAGE,
    alt: EF_DAMAGE2,
    target_effect: Some(EF_DAMAGE),
    armor_min: 12,
    armor_max: 42,
    armor_step: 6,
    weapon_min: 45,
    weapon_max: 81,
    weapon_step: 9,
    rate: 18,
    max_dest_pos: 7,
    reject_cythera: false,
    fail_strict_gt: false,
    crit_gloves_zero_cap: false,
};

const SPEC_MAGIC: MithrilSpec = MithrilSpec {
    primary: EF_MAGIC,
    alt: EF_MAGICADD,
    target_effect: Some(EF_MAGIC),
    armor_min: 6,
    armor_max: 14,
    armor_step: 2,
    weapon_min: 24,
    weapon_max: 36,
    weapon_step: 4,
    rate: 18,
    max_dest_pos: 7,
    reject_cythera: false,
    fail_strict_gt: true,
    crit_gloves_zero_cap: false,
};

const SPEC_DEFENSE: MithrilSpec = MithrilSpec {
    primary: EF_AC,
    alt: EF_ACADD2,
    target_effect: None,
    armor_min: 15,
    armor_max: 40,
    armor_step: 5,
    weapon_min: 15,
    weapon_max: 70,
    weapon_step: 10,
    rate: 50,
    max_dest_pos: 5,
    reject_cythera: true,
    fail_strict_gt: true,
    crit_gloves_zero_cap: false,
};

const SPEC_CRIT: MithrilSpec = MithrilSpec {
    primary: EF_CRITICAL,
    alt: EF_CRITICAL2,
    target_effect: Some(EF_CRITICAL2),
    armor_min: 50,
    armor_max: 90,
    armor_step: 10,
    weapon_min: 0,
    weapon_max: 0,
    weapon_step: 1,
    rate: 18,
    max_dest_pos: 7,
    reject_cythera: false,
    fail_strict_gt: true,
    crit_gloves_zero_cap: true,
};

pub(crate) fn log_dest_err(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    dest_type: i32,
    dest_pos: i32,
) {
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"err,use item fail dest ");
    push_i(lb, &mut lp, dest_type);
    push_b(lb, &mut lp, b" ");
    push_i(lb, &mut lp, dest_pos);
    emit_item_log_sys(sink, lb, lp);
}

#[inline]
pub(crate) fn reject_dest_only_equips(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
) -> bool {
    send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
    let mut lp = 0usize;
    push_b(&mut *ctx.log_buf, &mut lp, b"err,use item fail - dest");
    emit_item_log_player(ctx, sink, conn, lp);
    send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
    true
}

pub(crate) fn log_dest_and_sour_fx(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    tag: &[u8],
    dest_idx: i16,
    sanc: i32,
    sour: &Item,
) {
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, tag);
    push_i(lb, &mut lp, i32::from(dest_idx));
    push_b(lb, &mut lp, b"+");
    push_i(lb, &mut lp, sanc);
    push_b(lb, &mut lp, b" - (");
    push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
    push_b(lb, &mut lp, b")");
    emit_item_log_player(ctx, sink, conn, lp);
}

#[inline]
fn defense_scan(dest: &Item) -> (i32, u8) {
    for ef in &dest.effects {
        if ef.effect == EF_AC || ef.effect == EF_ACADD2 {
            return (i32::from(ef.value), ef.effect);
        }
    }
    (0, 0)
}

#[inline]
fn apply_mithril_success(dest: &mut Item, spec: &MithrilSpec, dest_pos: i32, is_weapon: bool) {
    for ef in &mut dest.effects {
        if ef.effect != spec.primary && ef.effect != spec.alt {
            continue;
        }
        if let Some(new_eff) = spec.target_effect {
            ef.effect = new_eff;
        }
        let (step, cap) = if spec.reject_cythera {
            if ef.effect == EF_AC {
                (spec.armor_step, spec.armor_max)
            } else {
                (spec.weapon_step, spec.weapon_max)
            }
        } else if spec.crit_gloves_zero_cap {
            let s = if is_weapon { spec.weapon_step } else { spec.armor_step };
            let c = if !is_weapon && dest_pos != 4 { spec.armor_max } else { 0 };
            (s, c)
        } else if is_weapon {
            (spec.weapon_step, spec.weapon_max)
        } else {
            (spec.armor_step, spec.armor_max)
        };
        let next = i32::from(ef.value) + step;
        ef.value = next.min(cap) as u8;
        break;
    }
}

#[inline]
fn apply_mithril_fail_dec(dest: &mut Item, spec: &MithrilSpec, is_weapon: bool) {
    for ef in &mut dest.effects {
        if ef.effect != spec.primary && ef.effect != spec.alt {
            continue;
        }
        if let Some(new_eff) = spec.target_effect {
            ef.effect = new_eff;
        }
        let step = if spec.reject_cythera {
            if ef.effect == EF_AC {
                spec.armor_step
            } else {
                spec.weapon_step
            }
        } else if spec.crit_gloves_zero_cap {
            10
        } else if is_weapon {
            spec.weapon_step
        } else {
            spec.armor_step
        };
        let cur = i32::from(ef.value);
        let ok = if spec.fail_strict_gt { cur > step } else { cur >= step };
        if ok {
            ef.value = (cur - step) as u8;
        }
        break;
    }
}

/// Handles `Vol 235..=238` (Barras de Mytril Dano/Magia/Defesa/Crítico).
pub(crate) fn handle_use_item_mithril_bars(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    let spec = match vol {
        235 => SPEC_DAMAGE,
        236 => SPEC_MAGIC,
        237 => SPEC_DEFENSE,
        238 => SPEC_CRIT,
        _ => return false,
    };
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

    if pkt.dest_type != 0 || pkt.dest_pos < 0 || pkt.dest_pos > spec.max_dest_pos || pkt.dest_pos <= 1 {
        return reject_dest_only_equips(ctx, sink, conn, pkt);
    }
    if spec.reject_cythera && (3500..=3507).contains(&dest_copy.index) {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let sanc = get_item_sanc(&dest_copy);
    if sanc < REF_10 || item_ability(ctx, &dest_copy, EF_MOBTYPE) != 1 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let is_weapon = pkt.dest_pos == 6 || pkt.dest_pos == 7;
    let (dam, min_add, max_add) = if spec.reject_cythera {
        let (d, eff) = defense_scan(&dest_copy);
        (d, 15, if eff == EF_AC { 40 } else { 70 })
    } else {
        let q_eff = spec.target_effect.unwrap_or(spec.primary);
        let d = item_ability_nosanc(ctx, &dest_copy, q_eff);
        let lo = if is_weapon { spec.weapon_min } else { spec.armor_min };
        let hi = if is_weapon { spec.weapon_max } else { spec.armor_max };
        (d, lo, hi)
    };
    if dam < min_add || dam >= max_add {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let mut rd = i32::from(ctx.sess.world.rng.next_u16() % 115);
    if rd > 100 {
        rd -= 15;
    }
    if rd <= spec.rate {
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            apply_mithril_success(d, &spec, pkt.dest_pos, is_weapon);
        }
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        log_dest_and_sour_fx(
            ctx,
            sink,
            conn,
            b"useitem,upgrade success ",
            dest_copy.index,
            sanc,
            &sour,
        );
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    } else if ctx.sess.world.rng.next_u16().is_multiple_of(7) {
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            apply_mithril_fail_dec(d, &spec, is_weapon);
        }
        log_dest_and_sour_fx(
            ctx,
            sink,
            conn,
            b"useitem,upgrade fail-- ",
            dest_copy.index,
            sanc,
            &sour,
        );
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    } else {
        log_dest_and_sour_fx(ctx, sink, conn, b"useitem,upgrade fail ", dest_copy.index, sanc, &sour);
        fail_emotion(ctx, sink, conn);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    }
    true
}
