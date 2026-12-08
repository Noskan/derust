//! Safe Rust port of `_MSG_TradingItem` with `TradeSlotSoA` 14-row cargo compaction.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_equip, send_hp_mode, send_item, send_score};
use crate::entities::progression::compute_mob_current_score;
use crate::items::ability::get_item_ability;
use crate::items::date::{check_item_date_at, set_item_date_at};
use crate::items::equip::can_equip;
use crate::items::inventory::carry_usable;
use crate::items::stack::{get_item_amount, is_stackable_item, set_item_amount};
use crate::items::{clear_item, remove_effect};
use crate::packets::trade_wire::{MSG_TRADING_ITEM_SIZE, MsgTradingItemWire};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::mount::mount_process;
use crate::systems::session_core::add_crack_error;
use crate::systems::trade_soa::compact_overflow_cargo;
use crate::systems::trade_state::{
    NN_ONLY_SUNDAY, SHARED_NN_CANT_WHEN_AUTO_TRADE, TRADE_MAX_CARRY_USABLE, TradeContext, TradeHandlerSink,
    emit_trade_log, format_code1_len, remove_trade_full, send_lang_msg,
};
use crate::tables::effects::{EF_POS, EF_UNIQUE};
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{
    ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_CARGO, MAX_EQUIP, MAX_MOB, MAX_USER, MOB_PEACE, USER_PLAY, VIEWGRIDX, VIEWGRIDY,
};

#[inline]
const fn is_guild_badge(idx: i16) -> bool {
    idx == 508 || idx == 522 || (idx >= 526 && idx <= 537)
}

fn validate_swap_slots(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    pkt: MsgTradingItemWire,
) -> Option<(bool, bool)> {
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut dst_is_equip = false;
    let mut src_is_equip = false;

    if i32::from(pkt.dest_place) != 0 {
        if i32::from(pkt.dest_place) == ITEM_PLACE_CARRY {
            if usize::from(pkt.dest_slot) >= TRADE_MAX_CARRY_USABLE {
                emit_trade_log(b"err,trading fails.SwapItem-Carry", &acc, ip, false, sink);
                return None;
            }
        } else if i32::from(pkt.dest_place) != ITEM_PLACE_CARGO {
            emit_trade_log(b"err,trading fails.SwapItem source type", &acc, ip, false, sink);
            return None;
        } else if usize::from(pkt.dest_slot) > MAX_CARGO {
            emit_trade_log(b"err,trading fails.SwapItem-Cargo", &acc, ip, false, sink);
            return None;
        }
    } else {
        if usize::from(pkt.dest_slot) >= MAX_EQUIP - 1 {
            emit_trade_log(b"err,trading fails.SwapItem-Equip", &acc, ip, false, sink);
            return None;
        }
        dst_is_equip = true;
        src_is_equip = true;
    }

    if i32::from(pkt.src_place) != 0 {
        if i32::from(pkt.src_place) == ITEM_PLACE_CARRY {
            if usize::from(pkt.src_slot) >= TRADE_MAX_CARRY_USABLE {
                emit_trade_log(b"DEBUG:Trading Fails.Swap-Carr", &acc, ip, false, sink);
                return None;
            }
        } else if i32::from(pkt.src_place) != ITEM_PLACE_CARGO {
            emit_trade_log(b"DEBUG:Trading Fails.SwapItem dest type", &acc, ip, false, sink);
            return None;
        } else if usize::from(pkt.src_slot) > MAX_CARGO {
            emit_trade_log(b"DEBUG:Trading Fails.Swap-Cargo", &acc, ip, false, sink);
            return None;
        }
    } else {
        if pkt.src_slot == 0 || usize::from(pkt.src_slot) >= MAX_EQUIP - 1 {
            emit_trade_log(b"DEBUG:Trading Fails.Swap-Equip", &acc, ip, false, sink);
            return None;
        }
        dst_is_equip = true;
        src_is_equip = true;
    }
    Some((dst_is_equip, src_is_equip))
}

/// Executes `_MSG_TradingItem` (`_MSG_TradingItem.cpp`).
pub fn exec_msg_trading_item(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgTradingItemWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 19);
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if opp != 0 {
        remove_trade_full(ctx, sink, opp);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        send_lang_msg(ctx, sink, conn, SHARED_NN_CANT_WHEN_AUTO_TRADE);
        return;
    }

    let (mut dp, ds) = (i32::from(pkt.dest_place), i32::from(pkt.dest_slot));
    let (mut sp, ss) = (i32::from(pkt.src_place), i32::from(pkt.src_slot));
    let is_ht_cargo =
        ctx.sess.world.mobs[conn].mob.class == 3 && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x2000) != 0;
    if (dp == ITEM_PLACE_CARGO || sp == ITEM_PLACE_CARGO) && !is_ht_cargo {
        let warp = usize::from(pkt.warp_id);
        let ok = (MAX_USER..MAX_MOB).contains(&warp)
            && warp < ctx.sess.world.mobs.len()
            && ctx.sess.world.mobs[warp].mode == MOB_PEACE
            && ctx.sess.world.mobs[warp].mob.merchant == 2
            && {
                let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
                let (wx, wy) = (ctx.sess.world.mobs[warp].target_x, ctx.sess.world.mobs[warp].target_y);
                cx >= wx - VIEWGRIDX && cx <= wx + VIEWGRIDX && cy >= wy - VIEWGRIDY && cy <= wy + VIEWGRIDY
            };
        if !ok {
            ctx.sess
                .world
                .with_dispatch(|w| crate::dispatch::unicast::send_client_signal(w, sink, conn, ESCENE_FIELD, 412));
            return;
        }
    }

    let Some((dst_is_equip, src_is_equip)) = validate_swap_slots(ctx, sink, conn, pkt) else {
        return;
    };
    if (dp == ITEM_PLACE_CARRY && !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, ds))
        || (sp == ITEM_PLACE_CARRY && !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, ss))
    {
        return;
    }

    let (Some(d_item), Some(s_item)) = (
        get_item_pointer(ctx.sess.world.mobs, ctx.sess.world.users, conn, dp, ds).copied(),
        get_item_pointer(ctx.sess.world.mobs, ctx.sess.world.users, conn, sp, ss).copied(),
    ) else {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(b"DEBUG:Trading Fails.Swap-Equip", &acc, ip, false, sink);
        return;
    };
    if (d_item.index == 747 || s_item.index == 747) && (dp == ITEM_PLACE_CARGO || sp == ITEM_PLACE_CARGO) {
        return;
    }

    let is_guild = (is_guild_badge(d_item.index) || is_guild_badge(s_item.index)) && dp == 0 && sp != 0;
    if is_guild && ctx.state.cfg.g_week != 0 && ctx.sess.world.mobs[conn].mob.base_score.level < 1000 {
        send_lang_msg(ctx, sink, conn, NN_ONLY_SUNDAY);
        return;
    }

    let soul_limit = (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x4000_0000) != 0;
    let face0 = i32::from(ctx.sess.world.mobs[conn].mob.equip[0].index);
    let can = if d_item.index != 0 && sp == ITEM_PLACE_EQUIP {
        can_equip(
            &d_item,
            &ctx.sess.world.mobs[conn].mob.current_score,
            ss,
            face0,
            &ctx.sess.world.mobs[conn].mob.equip,
            face0,
            soul_limit,
            ctx.sess.world.item_list,
        )
    } else {
        true
    };
    let you_can = if s_item.index != 0 && dp == ITEM_PLACE_EQUIP {
        can_equip(
            &s_item,
            &ctx.sess.world.mobs[conn].mob.current_score,
            ds,
            face0,
            &ctx.sess.world.mobs[conn].mob.equip,
            face0,
            soul_limit,
            ctx.sess.world.item_list,
        )
    } else {
        true
    };
    if !can || !you_can {
        return;
    }

    let mut save1 = s_item;
    let mut save2 = d_item;
    if save1.index == save2.index
        && is_stackable_item(save1.index)
        && get_item_amount(&save1) < 120
        && get_item_amount(&save2) < 120
    {
        let a1 = get_item_amount(&save1);
        let a2 = get_item_amount(&save2);
        let mut tamount = (if a1 <= 0 { 1 } else { a1 }) + (if a2 <= 0 { 1 } else { a2 });
        remove_effect(&mut save1, EF_UNIQUE);
        remove_effect(&mut save2, EF_UNIQUE);
        if tamount <= 119 {
            set_item_amount(&mut save1, tamount);
            clear_item(&mut save2);
        } else {
            set_item_amount(&mut save1, 120);
            tamount -= 120;
            if tamount >= 1 {
                set_item_amount(&mut save2, tamount.min(120));
            } else {
                clear_item(&mut save2);
            }
        }
        ctx.sess.world.with_dispatch(|w| {
            send_item(w, sink, conn, sp, ss, &save1);
            send_item(w, sink, conn, dp, ds, &save2);
        });
    }

    let today = ctx.state.cfg.today;
    for (item_mut, place, slot) in [(&mut save1, sp, ss), (&mut save2, dp, ds)] {
        if (4150..=4188).contains(&item_mut.index)
            && item_mut.effects[0].effect == 0
            && item_mut.effects[1].effect == 0
            && item_mut.effects[2].effect == 0
        {
            set_item_date_at(item_mut, 30, today);
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, place, slot, item_mut));
        }
    }
    for (item_mut, place, slot) in [(&mut save1, sp, ss), (&mut save2, dp, ds)] {
        if ((3980..=3989).contains(&item_mut.index) || (4150..=4188).contains(&item_mut.index))
            && check_item_date_at(item_mut, today)
        {
            clear_item(item_mut);
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, place, slot, item_mut));
        }
    }

    let l1 = format_code1_len(ctx, &save1);
    let l2 = crate::items::visual::write_item_code_buf_len(&save2, ctx.sess.world.item_list, &mut *ctx.state.code_buf2);
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"tradingitem, SrcType:");
    push_i(&mut *ctx.state.log_buf, &mut pos, sp);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" SrcSlot:");
    push_i(&mut *ctx.state.log_buf, &mut pos, ss);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" Item:");
    push_b(&mut *ctx.state.log_buf, &mut pos, &ctx.state.code_buf1[..l1]);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" DstType:");
    push_i(&mut *ctx.state.log_buf, &mut pos, dp);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" DstSlot:");
    push_i(&mut *ctx.state.log_buf, &mut pos, ds);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" Item:");
    push_b(&mut *ctx.state.log_buf, &mut pos, &ctx.state.code_buf2[..l2]);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_trade_log(&ctx.state.log_buf[..pos], &acc, ip, true, sink);

    if let Some(p) = get_item_pointer_mut(ctx.sess.world.mobs, ctx.sess.world.users, conn, sp, ss) {
        *p = save2;
    }
    if let Some(p) = get_item_pointer_mut(ctx.sess.world.mobs, ctx.sess.world.users, conn, dp, ds) {
        *p = save1;
    }
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref_mut()
    {
        if sp == ITEM_PLACE_CARRY {
            soa.set_carry_occupied(conn, ss as usize, save2.index != 0);
        }
        if dp == ITEM_PLACE_CARRY {
            soa.set_carry_occupied(conn, ds as usize, save1.index != 0);
        }
    }

    let use_soa = ctx.sess.world.use_soa;
    let list = ctx.sess.world.item_list;
    let (mobs, users) = (&mut ctx.sess.world.mobs, &mut ctx.sess.world.users);
    compute_mob_current_score(&mut mobs[conn], conn, users, &[], list, use_soa);

    let mut echo = [0u8; MSG_TRADING_ITEM_SIZE];
    echo.copy_from_slice(&raw[..MSG_TRADING_ITEM_SIZE]);
    let _ = DispatchSink::send_message(sink, conn, &echo, false);

    if ctx.sess.world.mobs[conn].mob.equip[6].index == 0 && ctx.sess.world.mobs[conn].mob.equip[7].index != 0 {
        let eq7 = ctx.sess.world.mobs[conn].mob.equip[7];
        if get_item_ability(&eq7, EF_POS, ctx.sess.world.item_list) != 128 {
            dp = ITEM_PLACE_EQUIP;
            sp = ITEM_PLACE_EQUIP;
            echo[12] = ITEM_PLACE_EQUIP as u8;
            echo[13] = 6;
            echo[14] = ITEM_PLACE_EQUIP as u8;
            echo[15] = 7;
            let _ = DispatchSink::send_message(sink, conn, &echo, false);
            ctx.sess.world.mobs[conn].mob.equip[6] = eq7;
            ctx.sess.world.mobs[conn].mob.equip[7] = Item::empty();
        }
    }

    ctx.sess.world.with_dispatch(|w| {
        if dst_is_equip {
            send_equip(w, sink, conn, conn);
        }
        if src_is_equip {
            send_score(w, sink, conn);
        }
    });
    if (2330..2360).contains(&save2.index) || (2330..2360).contains(&save1.index) {
        let mount = ctx.sess.world.mobs[conn].mob.equip[14];
        let ilist = ctx.sess.world.item_list;
        ctx.sess
            .world
            .with_dispatch(|w| mount_process(w, ilist, sink, conn, Some(&mount)));
    }
    if dp == ITEM_PLACE_CARGO || sp == ITEM_PLACE_CARGO {
        compact_overflow_cargo(ctx, sink, conn);
    }
}
