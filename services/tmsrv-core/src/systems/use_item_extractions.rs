//! `UseItem_Extractions.cpp` handler: Replation (`Vol 190`), Catalizador (`94`), Restaurador (`93`),
//! Extrações (`3021..=3026`), Selo das Almas (`Vol 206`), Bolsa do Andarilho (`3467`), and War Pack (`Vol 184`).

use dbsrv_core::protocol::CLASS_MASTER_SCELESTIAL;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_carry, send_emotion, send_etc, send_score};
use crate::items::date::{ItemDate, set_item_date_at};
use crate::items::sanc::get_item_sanc;
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_standard_parm;
use crate::packets::use_item_wire::{
    DN_SANCREQ, MSG_DB_PUT_IN_CAPSULE_OPCODE, MsgUseItemWire, NN_CASH_CHARGE_OK, NN_GOD2CHARONLY, NN_MAX_BAG,
    NN_MOUNT_GROWTH, NN_MOUNT_NOT_MATCH, NN_ONLY_TO_EQUIPS,
};
use crate::systems::item_bonus::set_item_bonus2;
use crate::systems::item_handlers_state::{EF_DONATE, get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::mount::mount_process;
use crate::systems::use_item_mithril::log_dest_err;
use crate::systems::use_item_refine_a::fail_emotion;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, item_ability, item_static_ability,
    send_use_fmt, send_use_item_at, send_use_lang,
};
use crate::systems::whisper_state::WhisperLocalTime;
use crate::tables::ITEM_PLACE_EQUIP;
use crate::tables::effects::{EF_DAMAGE, EF_ITEMLEVEL, EF_MOBTYPE};

#[inline]
fn mount_category(raw: i32) -> i32 {
    match raw {
        0..=2 => 0,
        3..=6 | 8..=11 => 1,
        7 | 12 | 24 => 2,
        13..=15 => 3,
        18..=20 | 25 => 4,
        21..=23 => 5,
        16..=17 => 6,
        other => other,
    }
}

#[inline]
fn log_player_str(ctx: &mut UseItemContext<'_, '_, '_>, sink: &mut dyn UseItemSink, conn: usize, msg: &[u8]) {
    let mut lp = 0usize;
    push_b(&mut *ctx.log_buf, &mut lp, msg);
    emit_item_log_player(ctx, sink, conn, lp);
}

fn handle_replation(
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
    if pkt.dest_type == 0 || pkt.dest_pos >= 60 {
        send_use_lang(ctx, sink, conn, NN_ONLY_TO_EQUIPS);
        log_player_str(ctx, sink, conn, b"err,use item fail - dest");
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let sanc = get_item_sanc(&dest_copy);
    let mtype = item_ability(ctx, &dest_copy, EF_MOBTYPE);
    let replation = if (4016..=4020).contains(&sour.index) {
        i32::from(sour.index) - 4015
    } else {
        i32::from(sour.index) - 4020
    };
    if sanc > 9 || (mtype != 0 && mtype != 2) || item_ability(ctx, &dest_copy, EF_ITEMLEVEL) != replation {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let use_soa = ctx.sess.world.use_soa;
    let list = ctx.sess.world.item_list;
    let mut after = dest_copy;
    if let Some(d) = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.dest_type,
        pkt.dest_pos,
    ) {
        set_item_bonus2(d, list, ctx.sess.world.rng, use_soa);
        after = *d;
    }
    send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,reset effect ");
    push_i(lb, &mut lp, i32::from(after.index));
    push_b(lb, &mut lp, b"+");
    push_i(lb, &mut lp, sanc);
    push_b(lb, &mut lp, b" - (");
    push_i(lb, &mut lp, i32::from(after.effects[0].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(after.effects[1].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(after.effects[2].effect));
    push_b(lb, &mut lp, b")");
    emit_item_log_player(ctx, sink, conn, lp);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

fn handle_mount_elixir(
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
    let base_idx = if vol == 94 { 2333 } else { 2363 };
    let cat_base = if vol == 94 { 3344 } else { 3351 };
    let cat = mount_category(i32::from(dest_copy.index) - base_idx);
    if pkt.dest_type != 0 || pkt.dest_pos != 14 || cat != (i32::from(sour.index) - cat_base) {
        send_use_lang(ctx, sink, conn, NN_MOUNT_NOT_MATCH);
        log_player_str(ctx, sink, conn, b"err,use item fail - dest");
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    if vol == 93 {
        let s_val = i16::from_le_bytes([dest_copy.effects[0].effect, dest_copy.effects[0].value]);
        if dest_copy.effects[1].value >= 50 || dest_copy.effects[1].value <= 5 || s_val <= 0 {
            log_player_str(ctx, sink, conn, b"err,use item fail - dest");
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
    }

    let r = if vol == 94 {
        (ctx.sess.world.rng.next_u16() % 20) as u8
    } else {
        (ctx.sess.world.rng.next_u16() % 2 + 1) as u8
    };
    let new_idx = if vol == 94 {
        let d = &mut ctx.sess.world.mobs[conn].mob.equip[14];
        d.index = d.index.wrapping_add(30);
        d.effects[1].value = r.wrapping_add(d.effects[1].effect);
        d.effects[1].effect = 0;
        d.effects[2].value = 0;
        let idx = d.index;
        send_use_lang(ctx, sink, conn, NN_MOUNT_GROWTH);
        let items = ctx.sess.world.item_list;
        ctx.sess
            .world
            .with_dispatch(|w| mount_process(w, items, sink, conn, None));
        idx
    } else {
        let d = &mut ctx.sess.world.mobs[conn].mob.equip[14];
        d.effects[1].value = d.effects[1].value.wrapping_add(r);
        d.index
    };

    fail_emotion(ctx, sink, conn);
    send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(
        lb,
        &mut lp,
        if vol == 94 {
            b"useitem,catalizador "
        } else {
            b"useitem,restaurador "
        },
    );
    push_i(lb, &mut lp, i32::from(new_idx));
    push_b(lb, &mut lp, b" - (");
    push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(sour.effects[1].value));
    push_b(lb, &mut lp, b",");
    push_i(lb, &mut lp, i32::from(sour.effects[2].value));
    push_b(lb, &mut lp, b")");
    emit_item_log_player(ctx, sink, conn, lp);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

fn handle_extraction(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    let slot = (sour.index - 3020) as usize;
    let extra = item_ability(ctx, sour, EF_ITEMLEVEL);
    let eq = ctx.sess.world.mobs[conn].mob.equip[slot];
    if eq.index == 0 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let valid = if extra <= 5 {
        let de = item_ability(ctx, &eq, EF_ITEMLEVEL);
        let dt = item_ability(ctx, &eq, EF_MOBTYPE);
        !((de != 0 && de != 5) || de != extra || (dt != 2 && dt != 0))
    } else if slot == 1 {
        (3500..=3507).contains(&eq.index)
    } else {
        item_ability(ctx, &eq, EF_MOBTYPE) == 1
    };
    if !valid {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    if get_item_sanc(&eq) != crate::tables::REF_11 {
        send_use_fmt(ctx, sink, conn, DN_SANCREQ, &[LangArg::Int(11)]);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let static_dmg = if slot == 5 {
        item_static_ability(ctx, &eq, EF_DAMAGE)
    } else {
        0
    };
    {
        let eq_mut = &mut ctx.sess.world.mobs[conn].mob.equip[slot];
        eq_mut.effects[1] = sour.effects[1];
        eq_mut.effects[2] = sour.effects[2];
        if slot == 5 && static_dmg != 0 {
            for eff_slot in &mut eq_mut.effects[1..=2] {
                if eff_slot.effect == EF_DAMAGE {
                    eff_slot.value = (i32::from(eff_slot.value) - static_dmg) as u8;
                }
            }
        }
    }

    send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, slot as i32);

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,extracao ");
    push_i(lb, &mut lp, i32::from(sour.index));
    push_b(lb, &mut lp, b"-");
    push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
    push_b(lb, &mut lp, b":");
    push_i(lb, &mut lp, i32::from(sour.effects[0].value));
    push_b(lb, &mut lp, b":");
    push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
    push_b(lb, &mut lp, b":");
    push_i(lb, &mut lp, i32::from(sour.effects[1].value));
    push_b(lb, &mut lp, b":");
    push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
    push_b(lb, &mut lp, b":");
    push_i(lb, &mut lp, i32::from(sour.effects[2].value));
    emit_item_log_player(ctx, sink, conn, lp);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    true
}

/// Handles `UseItem_Extractions.cpp` (Replation, Mount Elixirs, Extrações `3021..=3026`, Selo das Almas, Bolsa, War Pack).
pub fn handle_use_item_extractions_and_specials(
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

    if vol == 190 {
        return handle_replation(ctx, sink, conn, pkt, &sour, amount);
    }
    if vol == 94 || vol == 93 {
        return handle_mount_elixir(ctx, sink, conn, pkt, &sour, vol, amount);
    }
    if (3021..=3026).contains(&sour.index) {
        return handle_extraction(ctx, sink, conn, pkt, &sour, amount);
    }
    if vol == 206 {
        if sour.effects[0].effect == 0 {
            if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_SCELESTIAL {
                send_use_lang(ctx, sink, conn, NN_GOD2CHARONLY);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            sink.on_char_logout(conn);
            let slot = ctx.sess.session.ext[conn].slot;
            let out = encode_standard_parm(MSG_DB_PUT_IN_CAPSULE_OPCODE, conn as i16, 0, slot);
            sink.on_db_send_packet(&out);
        }
        return true;
    }
    if sour.index == 3467 {
        if ctx.sess.world.mobs[conn].mob.carry[60].index == 3467
            && ctx.sess.world.mobs[conn].mob.carry[61].index == 3467
        {
            send_use_lang(ctx, sink, conn, NN_MAX_BAG);
            return true;
        }
        let target = if ctx.sess.world.mobs[conn].mob.carry[60].index != 3467 {
            60
        } else {
            61
        };
        let lt = WhisperLocalTime::from_unix_local(ctx.cfg.wall_unix_secs, ctx.cfg.tz_offset_secs);
        let now_date = ItemDate {
            year: lt.year,
            month: lt.mon,
            day: lt.day,
        };
        let bag = &mut ctx.sess.world.mobs[conn].mob.carry[target];
        bag.index = 3467;
        set_item_date_at(bag, 30, now_date);
        ctx.sess.world.with_dispatch(|w| {
            send_carry(w, sink, conn);
            send_score(w, sink, conn);
            send_etc(w, sink, conn);
        });
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        ctx.sess.world.with_dispatch(|w| send_carry(w, sink, conn));
        return true;
    }
    if vol == 184 {
        let donate = item_ability(ctx, &sour, EF_DONATE);
        ctx.sess.session.ext[conn].donate = ctx.sess.session.ext[conn].donate.wrapping_add(donate);
        send_use_lang(ctx, sink, conn, NN_CASH_CHARGE_OK);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
        return true;
    }
    false
}
