//! Refine & potion handlers part B (`PO/PL` normal & mount-egg paths + `UseItem_PotionsAndRefine` router).

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_emotion, send_score};
use crate::items::inventory::carry_usable;
use crate::items::sanc::{get_item_gem, get_item_sanc, get_item_sanc_success, get_success_rate_with, set_item_sanc};
use crate::packets::use_item_wire::{
    MsgUseItemWire, NN_CANT_REFINE_MORE, NN_FAIL_TO_REFINE, NN_INCU_WAIT_MORE, NN_INCUBATED, NN_ONLY_TO_EQUIPS,
    NN_REFINE_SUCCESS,
};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::mount::mount_process;
use crate::systems::use_item_refine_a::{
    fail_emotion, handle_vol1_potion, log_refine_effects, refine_arch_stone, refine_earring_plus10,
    refine_sealed_or_celestial,
};
use crate::systems::use_item_refine_c::handle_use_item_refine_c;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, emit_item_log_sys, ensure_refine_slot,
    item_ability, item_bonus_ability, item_static_ability, recompute_use_score, send_use_item_at, send_use_lang,
};
use crate::tables::effects::{EF_INCUBATE, EF_INCUDELAY, EF_ITEMLEVEL, EF_MOBTYPE, EF_NOSANC, EF_VOLATILE};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, REF_10, REF_11, REF_14};

#[inline]
fn is_sealed_id(id: i16) -> bool {
    (1234..=1237).contains(&id)
        || (1369..=1372).contains(&id)
        || (1519..=1522).contains(&id)
        || (1669..=1672).contains(&id)
        || (1901..=1910).contains(&id)
        || id == 1714
}

fn handle_po_pl_refine(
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
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"err,use item fail dest ");
        push_i(lb, &mut lp, pkt.dest_type);
        push_b(lb, &mut lp, b" ");
        push_i(lb, &mut lp, pkt.dest_pos);
        emit_item_log_sys(sink, lb, lp);
        return true;
    };
    let egg = (2300..2330).contains(&dest_copy.index);

    if pkt.dest_type == ITEM_PLACE_CARRY && carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pkt.dest_pos) {
        if item_ability(ctx, &dest_copy, EF_VOLATILE) != 0 {
            send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        if item_static_ability(ctx, &dest_copy, EF_NOSANC) != 0 {
            send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        if is_sealed_id(dest_copy.index) {
            return refine_sealed_or_celestial(ctx, sink, conn, pkt, sour, vol, amount, true);
        }
        send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    if (pkt.dest_type == ITEM_PLACE_EQUIP && pkt.dest_pos == 0)
        || pkt.dest_type != 0
        || (pkt.dest_pos > 11 && pkt.dest_pos < 15 && !matches!(dest_copy.index, 753 | 769 | 1726) && !egg)
    {
        send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
        let lp = {
            let lb = &mut *ctx.log_buf;
            let mut p = 0;
            push_b(lb, &mut p, b"err,use item fail - dest");
            p
        };
        emit_item_log_player(ctx, sink, conn, lp);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    if item_ability(ctx, &dest_copy, EF_VOLATILE) != 0 {
        send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if item_static_ability(ctx, &dest_copy, EF_NOSANC) != 0 {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let mut sanc = get_item_sanc(&dest_copy);
    let itemtype = item_ability(ctx, &dest_copy, EF_MOBTYPE);
    if sanc >= 6 && vol == 4 {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if itemtype == 3 {
        return refine_sealed_or_celestial(ctx, sink, conn, pkt, sour, vol, amount, false);
    }
    if (1752..=1759).contains(&dest_copy.index) {
        return refine_arch_stone(ctx, sink, conn, pkt, sour, amount, dest_copy.index, sanc);
    }
    let dest_pos_flag = ctx
        .sess
        .world
        .item_list
        .get(i32::from(dest_copy.index))
        .map_or(0, |e| e.pos);
    if (9..=REF_14).contains(&sanc) && vol == 5 && pkt.dest_pos == 8 && dest_pos_flag == 256 {
        return refine_earring_plus10(ctx, sink, conn, pkt, amount, sanc);
    }
    if sanc == 9 || !(0..REF_11).contains(&sanc) || (sanc >= 9 && dest_copy.index == 769) {
        send_use_lang(ctx, sink, conn, NN_CANT_REFINE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let mut sanc_success = get_item_sanc_success(&dest_copy);
    if sanc < 0 {
        sanc = 0;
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
    if egg
        && ctx.sess.world.mobs[conn].mob.base_score.level < 999
        && item_bonus_ability(ctx, &dest_copy, EF_INCUDELAY) > 0
    {
        send_use_lang(ctx, sink, conn, NN_INCU_WAIT_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let ori_lacto = vol - 4;
    let rate_succ = if sour.index != 4141 {
        get_success_rate_with(&dest_copy, ori_lacto, &ctx.cfg.sanc_rate)
    } else {
        get_success_rate_with(&dest_copy, 2, &ctx.cfg.sanc_rate)
    };
    let rd = i32::from(ctx.sess.world.rng.next_u16() % 100);
    let item_grade = item_ability(ctx, &dest_copy, EF_ITEMLEVEL);

    if rd <= rate_succ && rate_succ != 0 {
        if sanc == REF_10 {
            let gem = get_item_gem(&dest_copy);
            if let Some(d) = get_item_pointer_mut(
                ctx.sess.world.mobs,
                ctx.sess.world.users,
                conn,
                pkt.dest_type,
                pkt.dest_pos,
            ) {
                set_item_sanc(d, 11, gem);
            }
        } else {
            if (1..=5).contains(&item_grade) {
                sanc += ctx.cfg.sanc_grade[ori_lacto.clamp(0, 1) as usize][(item_grade - 1) as usize];
                if sanc >= 6 && vol == 4 {
                    sanc = 6;
                } else if sanc > 9 {
                    sanc = 9;
                }
            } else {
                sanc += 1;
            }
            if let Some(d) = get_item_pointer_mut(
                ctx.sess.world.mobs,
                ctx.sess.world.users,
                conn,
                pkt.dest_type,
                pkt.dest_pos,
            ) {
                set_item_sanc(d, sanc, 0);
            }
        }
        recompute_use_score(ctx, conn);
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        let d_after = get_item_pointer(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        )
        .map_or(dest_copy, |d| *d);
        log_refine_effects(ctx, sink, conn, true, d_after.index, sanc, &d_after);
        send_use_lang(ctx, sink, conn, NN_REFINE_SUCCESS);
        if egg {
            let incurand = (ctx.sess.world.rng.next_u16() & 3) as u8;
            let inc_val = item_bonus_ability(ctx, &dest_copy, EF_INCUBATE);
            let grown = sanc >= inc_val;
            let mount_rand = ((ctx.sess.world.rng.next_u16() % 20) + 10) as u8;
            if let Some(d) = get_item_pointer_mut(
                ctx.sess.world.mobs,
                ctx.sess.world.users,
                conn,
                pkt.dest_type,
                pkt.dest_pos,
            ) {
                d.effects[2].effect = EF_INCUDELAY;
                d.effects[2].value = incurand + 6;
                if grown {
                    d.index += 30;
                    let hp = 20_000i16.to_le_bytes();
                    d.effects[0] = ItemEffect {
                        effect: hp[0],
                        value: hp[1],
                    };
                    d.effects[1] = ItemEffect {
                        effect: 1,
                        value: mount_rand,
                    };
                    d.effects[2] = ItemEffect { effect: 30, value: 1 };
                }
            }
            if grown {
                send_use_lang(ctx, sink, conn, NN_INCUBATED);
                let items = ctx.sess.world.item_list;
                ctx.sess
                    .world
                    .with_dispatch(|w| mount_process(w, items, sink, conn, None));
                send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
            }
        }
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    } else {
        send_use_lang(ctx, sink, conn, NN_FAIL_TO_REFINE);
        log_refine_effects(ctx, sink, conn, false, dest_copy.index, sanc, &dest_copy);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        if (ctx.sess.world.rng.next_u16() % 4) <= 2 && (ori_lacto == 1 || (sanc <= 5 && ori_lacto == 0)) {
            sanc_success += 1;
        }
        let incu = if egg {
            Some((ctx.sess.world.rng.next_u16() & 3) as u8)
        } else {
            None
        };
        if let Some(d) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.dest_type,
            pkt.dest_pos,
        ) {
            if let Some(iv) = incu {
                d.effects[2].effect = EF_INCUDELAY;
                d.effects[2].value = iv;
            }
            if sanc != REF_10 {
                set_item_sanc(d, sanc, sanc_success);
            }
        }
        send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        fail_emotion(ctx, sink, conn);
    }
    true
}

/// Dispatches `UseItem_PotionsAndRefine` (`UseItem_Refine.cpp`).
#[inline(never)]
pub fn handle_use_item_potions_and_refine(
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
        return false;
    };
    match vol {
        1 => handle_vol1_potion(ctx, sink, conn, pkt, &sour, amount),
        4 | 5 => handle_po_pl_refine(ctx, sink, conn, pkt, &sour, vol, amount),
        other => handle_use_item_refine_c(ctx, sink, conn, pkt, &sour, other, amount),
    }
}
