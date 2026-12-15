//! Mercado Global Offline (`TMSrv` side: `0x03F2` / `0x03F3` <-> `0x08F2` / `0x04F3` / `0x04F4`).
//!
//! Enforces city/safe-zone access, item negotiability, atomic inventory/gold handoff (`save_user`
//! before `DB_MARKET_REQ`), city guild tax reversion (`guild_imposto_id[village]` + Noatun `[4]`),
//! real-time counterparty chat notifications, and zero-loss rollback on DB error or mid-flight
//! disconnect.

use dbsrv_core::protocol::market_wire::{
    ClientMarketBody, ClientMarketReq, DbMarketBody, DbMarketNotify, DbMarketReq, DbMarketResp, MarketStatus,
    MarketSubOp, copy_fixed_name, encode_client_market_resp, encode_notify_push_body,
};
use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_cargo_coin, send_client_message, send_etc, send_item};
use crate::items::ability::get_item_ability;
use crate::items::inventory::{can_carry_slot, carry_usable};
use crate::items::stack::{consume_item_amount, get_item_amount, is_stackable_item, set_item_amount, stack_item_in_carry};
use crate::systems::session_lifecycle::save_user;
use crate::systems::trade_state::{
    EF_NOTRADE, SHARED_IMPOSTO_CAP, SHARED_MAX_COIN_CAP, TradeContext, TradeHandlerSink,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::effects::{EF_ITEMLEVEL, EF_KEYID, EF_QUEST, EF_VOLATILE};
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{MAX_CARGO, MAX_CARRY, MAX_ITEMLIST, MAX_MOB, MAX_USER, MOB_EMPTY, USER_PLAY};
use crate::world::get_village;

/// Fallback city tax percentage when `guild_zones[village].tax == 0`.
pub const MARKET_DEFAULT_TAX_PCT: u8 = 5;
/// Safety auto-expiry for an inflight DB market lock if `DBSrv` reconnects mid-flight.
const MARKET_INFLIGHT_TIMEOUT_SECS: u32 = 15;

#[inline]
const fn is_market_restricted_item(idx: i16) -> bool {
    idx <= 0
        || idx == 508
        || idx == 3993
        || idx == 747
        || idx == 509
        || idx == 522
        || (idx >= 526 && idx <= 531)
        || idx == 446
}

/// Maps an `ItemList` entry to a stable Mercado Global category (`0..=6`).
///
/// - `0`: Armas & Escudos
/// - `1`: Armaduras
/// - `2`: Acessórios & Capas
/// - `3`: Poções & Comida
/// - `4`: Refinação (Poeiras, Restos, Pedras)
/// - `5`: Montarias, Ovos & Âmagos
/// - `6`: Diversos
#[must_use]
pub fn classify_market_category(item_index: i16, item_list: &ItemList) -> i16 {
    let Some(entry) = item_list.get(i32::from(item_index)) else {
        return 6;
    };
    let pos_u16 = entry.pos as u16;
    if (pos_u16 & (0x0040 | 0x0080)) != 0 {
        return 0;
    }
    if (pos_u16 & (0x0002 | 0x0004 | 0x0008 | 0x0010 | 0x0020)) != 0 {
        return 1;
    }
    if (pos_u16 & 0x4000) != 0 {
        return 5;
    }
    if (pos_u16 & (0x0100 | 0x0200 | 0x0400 | 0x0800 | 0x1000 | 0x2000 | 0x8000)) != 0 {
        return 2;
    }
    let dummy = Item {
        index: item_index,
        effects: Default::default(),
    };
    let vol = get_item_ability(&dummy, EF_VOLATILE, item_list);
    if matches!(item_index, 2300..=2419) || matches!(vol, 93 | 94) {
        return 5;
    }
    if matches!(vol, 1 | 6 | 15) {
        return 3;
    }
    if matches!(
        item_index,
        412 | 413 | 419 | 420 | 697 | 2441..=2444 | 3318 | 3324..=3326 | 4131..=4141
    ) || matches!(vol, 4 | 5 | 9 | 186 | 190 | 235 | 242)
    {
        return 4;
    }
    6
}

/// Returns equipment grade (`1=A .. 6=F`, or `0` if ungraded).
#[must_use]
pub fn market_item_grade(item: &Item, item_list: &ItemList) -> i16 {
    let il = get_item_ability(item, EF_ITEMLEVEL, item_list);
    if (1..=6).contains(&il) { il as i16 } else { 0 }
}

/// Returns `true` if `item` can be traded as a stackable commodity in Mercado Global.
#[must_use]
pub fn is_market_stackable(item: &Item, item_list: &ItemList) -> bool {
    if is_stackable_item(item.index) || get_item_amount(item) > 0 {
        return true;
    }
    let Some(entry) = item_list.get(i32::from(item.index)) else {
        return false;
    };
    if entry.pos != 0 {
        return false;
    }
    let vol = get_item_ability(item, EF_VOLATILE, item_list);
    matches!(vol, 1 | 4 | 5 | 6 | 9 | 15 | 93 | 94)
}

/// Returns `true` if `item_index` is eligible for fungible Buy Orders (`pos == 0`, tradeable).
#[must_use]
pub fn is_buy_order_eligible(item_index: i16, item_list: &ItemList) -> bool {
    if is_market_restricted_item(item_index) || (item_index as usize) >= MAX_ITEMLIST {
        return false;
    }
    let Some(entry) = item_list.get(i32::from(item_index)) else {
        return false;
    };
    if entry.pos != 0 {
        return false;
    }
    let dummy = Item {
        index: item_index,
        effects: Default::default(),
    };
    if get_item_ability(&dummy, EF_NOTRADE, item_list) != 0 || get_item_ability(&dummy, EF_KEYID, item_list) != 0 {
        return false;
    }
    true
}

fn is_item_tradeable(item: &Item, item_list: &ItemList) -> bool {
    if is_market_restricted_item(item.index) || (item.index as usize) >= MAX_ITEMLIST {
        return false;
    }
    if item_list.get(i32::from(item.index)).is_none() {
        return false;
    }
    if get_item_ability(item, EF_NOTRADE, item_list) != 0
        || get_item_ability(item, EF_KEYID, item_list) != 0
        || item.effects.iter().any(|ef| ef.effect == EF_QUEST)
    {
        return false;
    }
    true
}

fn city_tax_for_village(ctx: &TradeContext<'_, '_, '_>, village: i32) -> u8 {
    if !(0..5).contains(&village) {
        return MARKET_DEFAULT_TAX_PCT;
    }
    let raw = ctx.sess.world.state.guild_zones[village as usize].tax;
    if raw > 0 {
        raw.clamp(1, 20) as u8
    } else {
        MARKET_DEFAULT_TAX_PCT
    }
}

fn send_error_to_client(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    sub_op: MarketSubOp,
    status: MarketStatus,
    tax_pct: u8,
    req_id: u32,
) {
    if let Some(pkt) = encode_client_market_resp(
        conn as u16,
        ctx.sess.world.state.current_time,
        sub_op,
        status,
        tax_pct,
        req_id,
        -1,
        &[],
    ) {
        let _ = sink.send_one_message(conn, &pkt);
    }
}

fn find_free_carry_slot(carry: &[Item; MAX_CARRY]) -> Option<usize> {
    (0..MAX_CARRY - 4).find(|&i| can_carry_slot(carry, i) && carry[i].index == 0)
}

/// Credits market sales tax to the owning guild's tax collector NPC for `village` and Noatun (`4`),
/// matching `trade_autotrade.rs:266-283` without double-crediting when `village == 4`.
pub fn credit_city_guild_tax(ctx: &mut TradeContext<'_, '_, '_>, village: i8, tax_paid: i64) {
    if tax_paid <= 0 || !(0..5).contains(&village) {
        return;
    }
    let zv = village as usize;
    let zones: &[usize] = if zv == 4 { &[4] } else { &[zv, 4] };
    for &zone in zones {
        let imp_id = ctx.guild_imposto_id[zone];
        let expected = ctx.sess.world.state.guild_zones[zone].charge_guild;
        if (MAX_USER..MAX_MOB).contains(&imp_id)
            && imp_id < ctx.sess.world.mobs.len()
            && ctx.sess.world.mobs[imp_id].mode != MOB_EMPTY
            && i32::from(ctx.sess.world.mobs[imp_id].mob.guild) == expected
            && ctx.sess.world.mobs[imp_id].mob.exp < SHARED_IMPOSTO_CAP
        {
            ctx.sess.world.mobs[imp_id].mob.exp = ctx.sess.world.mobs[imp_id]
                .mob
                .exp
                .saturating_add(tax_paid)
                .min(SHARED_IMPOSTO_CAP);
        }
    }
}

fn format_gold_pt(v: i64) -> String {
    let neg = v < 0;
    let s = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let rem = s.len() % 3;
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (i == rem || (i > rem && (i - rem) % 3 == 0)) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

/// Handles a client `MSG_MarketReq` (`0x03F2`) packet on `TMSrv`.
pub fn exec_msg_market_req(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(req) = ClientMarketReq::decode(raw) else {
        return;
    };
    let sub_op = match &req.body {
        ClientMarketBody::BrowseListings { .. } => MarketSubOp::BrowseListings,
        ClientMarketBody::BrowseBuyOrders { .. } => MarketSubOp::BrowseBuyOrders,
        ClientMarketBody::ItemPriceStats { .. } => MarketSubOp::ItemPriceStats,
        ClientMarketBody::MyDashboard => MarketSubOp::MyDashboard,
        ClientMarketBody::CreateListing { .. } => MarketSubOp::CreateListing,
        ClientMarketBody::BuyListing { .. } => MarketSubOp::BuyListing,
        ClientMarketBody::CancelListing { .. } => MarketSubOp::CancelListing,
        ClientMarketBody::CreateBuyOrder { .. } => MarketSubOp::CreateBuyOrder,
        ClientMarketBody::FillBuyOrder { .. } => MarketSubOp::FillBuyOrder,
        ClientMarketBody::CancelBuyOrder { .. } => MarketSubOp::CancelBuyOrder,
        ClientMarketBody::ClaimDelivery { .. } => MarketSubOp::ClaimDelivery,
        ClientMarketBody::DepositGold { .. } => MarketSubOp::DepositGold,
        ClientMarketBody::WithdrawGold { .. } => MarketSubOp::WithdrawGold,
    };

    if ctx.sess.world.users[conn].mode != USER_PLAY || ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 {
        return;
    }
    if ctx.sess.session.ext[conn].trade_opponent_id != 0 || ctx.sess.world.users[conn].trade_mode != 0 {
        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::Busy, MARKET_DEFAULT_TAX_PCT, req.req_id);
        return;
    }

    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let village = get_village(tx, ty);
    if !(0..5).contains(&village) {
        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::NotInCity, MARKET_DEFAULT_TAX_PCT, req.req_id);
        return;
    }
    let tax_pct = city_tax_for_village(ctx, village);

    // Prevent overlapping mutations for the same player (with automatic safety timeout).
    let now_sec = ctx.sess.session.sec_counter;
    if !sub_op.is_read_only() && sub_op != MarketSubOp::MyDashboard {
        let u = &mut ctx.sess.world.users[conn];
        if u.market_op_inflight && now_sec.saturating_sub(u.market_op_since_sec) < MARKET_INFLIGHT_TIMEOUT_SECS {
            send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::Busy, tax_pct, req.req_id);
            return;
        }
    }

    let acc_name = ctx.sess.world.users[conn].account_name;
    let char_name = copy_fixed_name(&String::from_utf8_lossy(cstr_bytes(
        &ctx.sess.world.mobs[conn].mob.mob_name,
    )));

    let db_body = match req.body {
        ClientMarketBody::BrowseListings {
            category,
            grade,
            min_sanc,
            stat_kind,
            stat_min,
            max_price,
            sort,
            page,
            items,
        } => DbMarketBody::BrowseListings {
            category,
            grade,
            min_sanc,
            stat_kind,
            stat_min,
            max_price,
            sort,
            page,
            items,
        },
        ClientMarketBody::BrowseBuyOrders { category, page, items } => {
            DbMarketBody::BrowseBuyOrders { category, page, items }
        }
        ClientMarketBody::ItemPriceStats { item_index, sanc_opt } => {
            DbMarketBody::ItemPriceStats { item_index, sanc_opt }
        }
        ClientMarketBody::MyDashboard => DbMarketBody::MyDashboard,
        ClientMarketBody::CreateListing {
            source,
            slot,
            quantity,
            unit_price,
            duration_hours,
        } => {
            if unit_price <= 0 || unit_price > 1_000_000_000_000 || quantity == 0 || quantity > 120 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            let slot_idx = usize::from(slot);
            let slot_item = match source {
                0 => {
                    if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, i32::from(slot)) {
                        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                        return;
                    }
                    ctx.sess.world.mobs[conn].mob.carry[slot_idx]
                }
                1 => {
                    if slot_idx >= MAX_CARGO {
                        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                        return;
                    }
                    ctx.sess.world.users[conn].cargo[slot_idx]
                }
                _ => {
                    send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                    return;
                }
            };
            if slot_item.index <= 0 || !is_item_tradeable(&slot_item, ctx.sess.world.item_list) {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::NotTradeable, tax_pct, req.req_id);
                return;
            }
            let stackable = is_market_stackable(&slot_item, ctx.sess.world.item_list);
            let available_qty = if stackable {
                get_item_amount(&slot_item).max(1)
            } else {
                1
            };
            let qty_i32 = i32::from(quantity);
            if (!stackable && qty_i32 != 1) || qty_i32 > available_qty {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            if unit_price.checked_mul(i64::from(qty_i32)).is_none() {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            let category = classify_market_category(slot_item.index, ctx.sess.world.item_list);
            let grade = market_item_grade(&slot_item, ctx.sess.world.item_list);

            // Build the exact listed item snapshot (with adjusted stack quantity).
            let mut listed_item = slot_item;
            if stackable {
                set_item_amount(&mut listed_item, qty_i32);
            }

            // Remove/decrement item from slot in RAM, then flush save_user BEFORE DB_MARKET_REQ (sem taxa antecipada).
            match source {
                0 => {
                    if stackable && available_qty > qty_i32 {
                        consume_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[slot_idx], qty_i32);
                    } else {
                        ctx.sess.world.mobs[conn].mob.carry[slot_idx] = Item::empty();
                    }
                    let updated = ctx.sess.world.mobs[conn].mob.carry[slot_idx];
                    if ctx.sess.world.use_soa
                        && let Some(soa) = ctx.slot_soa.as_deref_mut()
                    {
                        soa.set_carry_occupied(conn, slot_idx, updated.index != 0);
                    }
                    ctx.sess
                        .world
                        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot_idx as i32, &updated));
                }
                _ => {
                    if stackable && available_qty > qty_i32 {
                        consume_item_amount(&mut ctx.sess.world.users[conn].cargo[slot_idx], qty_i32);
                    } else {
                        ctx.sess.world.users[conn].cargo[slot_idx] = Item::empty();
                    }
                    let updated = ctx.sess.world.users[conn].cargo[slot_idx];
                    ctx.sess
                        .world
                        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, slot_idx as i32, &updated));
                }
            }
            save_user(ctx.sess, sink, conn, 1);

            DbMarketBody::CreateListing {
                item: listed_item,
                category,
                grade,
                is_stackable: stackable,
                quantity,
                unit_price,
                duration_hours,
                source,
                slot,
                fee_paid: 0,
            }
        }
        ClientMarketBody::BuyListing {
            listing_id,
            quantity,
            extra_gold,
        } => {
            if listing_id <= 0 || quantity == 0 || extra_gold < 0 || extra_gold > ctx.sess.world.mobs[conn].mob.coin {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            if extra_gold > 0 {
                ctx.sess.world.mobs[conn].mob.coin -= extra_gold;
                ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                save_user(ctx.sess, sink, conn, 1);
            }
            DbMarketBody::BuyListing {
                listing_id,
                quantity,
                extra_deposit: i64::from(extra_gold),
            }
        }
        ClientMarketBody::CancelListing { listing_id } => {
            if listing_id <= 0 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            DbMarketBody::CancelListing { listing_id }
        }
        ClientMarketBody::CreateBuyOrder {
            item_index,
            quantity,
            unit_price,
            duration_hours,
            extra_gold,
        } => {
            if !is_buy_order_eligible(item_index, ctx.sess.world.item_list)
                || quantity == 0
                || quantity > 1000
                || unit_price <= 0
                || unit_price > 1_000_000_000_000
                || extra_gold < 0
                || extra_gold > ctx.sess.world.mobs[conn].mob.coin
            {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            let category = classify_market_category(item_index, ctx.sess.world.item_list);
            if extra_gold > 0 {
                ctx.sess.world.mobs[conn].mob.coin -= extra_gold;
                ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                save_user(ctx.sess, sink, conn, 1);
            }
            DbMarketBody::CreateBuyOrder {
                item_index,
                category,
                quantity,
                unit_price,
                duration_hours,
                extra_deposit: i64::from(extra_gold),
            }
        }
        ClientMarketBody::FillBuyOrder {
            order_id,
            source,
            slot,
            quantity,
        } => {
            if order_id <= 0 || quantity == 0 || quantity > 120 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            let slot_idx = usize::from(slot);
            let slot_item = match source {
                0 => {
                    if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, i32::from(slot)) {
                        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                        return;
                    }
                    ctx.sess.world.mobs[conn].mob.carry[slot_idx]
                }
                1 => {
                    if slot_idx >= MAX_CARGO {
                        send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                        return;
                    }
                    ctx.sess.world.users[conn].cargo[slot_idx]
                }
                _ => {
                    send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                    return;
                }
            };
            if !is_item_tradeable(&slot_item, ctx.sess.world.item_list)
                || !is_buy_order_eligible(slot_item.index, ctx.sess.world.item_list)
            {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::NotTradeable, tax_pct, req.req_id);
                return;
            }
            let available_qty = get_item_amount(&slot_item).max(1);
            let qty_i32 = i32::from(quantity);
            if qty_i32 > available_qty {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }

            let mut filled_item = slot_item;
            set_item_amount(&mut filled_item, qty_i32);

            match source {
                0 => {
                    if available_qty > qty_i32 {
                        consume_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[slot_idx], qty_i32);
                    } else {
                        ctx.sess.world.mobs[conn].mob.carry[slot_idx] = Item::empty();
                    }
                    let updated = ctx.sess.world.mobs[conn].mob.carry[slot_idx];
                    if ctx.sess.world.use_soa
                        && let Some(soa) = ctx.slot_soa.as_deref_mut()
                    {
                        soa.set_carry_occupied(conn, slot_idx, updated.index != 0);
                    }
                    ctx.sess
                        .world
                        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot_idx as i32, &updated));
                }
                _ => {
                    if available_qty > qty_i32 {
                        consume_item_amount(&mut ctx.sess.world.users[conn].cargo[slot_idx], qty_i32);
                    } else {
                        ctx.sess.world.users[conn].cargo[slot_idx] = Item::empty();
                    }
                    let updated = ctx.sess.world.users[conn].cargo[slot_idx];
                    ctx.sess
                        .world
                        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, slot_idx as i32, &updated));
                }
            }
            save_user(ctx.sess, sink, conn, 1);

            DbMarketBody::FillBuyOrder {
                order_id,
                item: filled_item,
                quantity,
                source,
                slot,
            }
        }
        ClientMarketBody::CancelBuyOrder { order_id } => {
            if order_id <= 0 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            DbMarketBody::CancelBuyOrder { order_id }
        }
        ClientMarketBody::ClaimDelivery { delivery_id } => {
            if delivery_id <= 0 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            if find_free_carry_slot(&ctx.sess.world.mobs[conn].mob.carry).is_none() {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InventoryFull, tax_pct, req.req_id);
                return;
            }
            DbMarketBody::ClaimDelivery { delivery_id }
        }
        ClientMarketBody::DepositGold { source, amount } => {
            if amount <= 0 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            match source {
                0 => {
                    if ctx.sess.world.mobs[conn].mob.coin < amount {
                        send_error_to_client(
                            ctx,
                            sink,
                            conn,
                            sub_op,
                            MarketStatus::InsufficientFunds,
                            tax_pct,
                            req.req_id,
                        );
                        return;
                    }
                    ctx.sess.world.mobs[conn].mob.coin -= amount;
                    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                }
                1 => {
                    if ctx.sess.world.users[conn].coin < amount {
                        send_error_to_client(
                            ctx,
                            sink,
                            conn,
                            sub_op,
                            MarketStatus::InsufficientFunds,
                            tax_pct,
                            req.req_id,
                        );
                        return;
                    }
                    ctx.sess.world.users[conn].coin -= amount;
                    ctx.sess.world.with_dispatch(|w| send_cargo_coin(w, sink, conn));
                }
                _ => {
                    send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                    return;
                }
            }
            save_user(ctx.sess, sink, conn, 1);
            DbMarketBody::DepositGold {
                source,
                amount: i64::from(amount),
            }
        }
        ClientMarketBody::WithdrawGold { dest, amount } => {
            if amount <= 0 {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                return;
            }
            let cur_coin = match dest {
                0 => i64::from(ctx.sess.world.mobs[conn].mob.coin),
                1 => i64::from(ctx.sess.world.users[conn].coin),
                _ => {
                    send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::InvalidParams, tax_pct, req.req_id);
                    return;
                }
            };
            if cur_coin + i64::from(amount) > SHARED_MAX_COIN_CAP {
                send_error_to_client(ctx, sink, conn, sub_op, MarketStatus::CoinCap, tax_pct, req.req_id);
                return;
            }
            DbMarketBody::WithdrawGold {
                dest,
                amount: i64::from(amount),
            }
        }
    };

    if !sub_op.is_read_only() && sub_op != MarketSubOp::MyDashboard {
        ctx.sess.world.users[conn].market_op_inflight = true;
        ctx.sess.world.users[conn].market_op_since_sec = now_sec;
    }

    let db_req = DbMarketReq {
        conn: conn as u16,
        req_id: req.req_id,
        account_name: acc_name,
        char_name,
        village: village as i8,
        tax_pct,
        body: db_body,
    };
    if let Some(pkt) = db_req.encode(ctx.sess.world.state.current_time) {
        sink.on_db_send_packet(&pkt);
    }
}

fn send_db_recovery(
    ctx: &TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: u16,
    account_name: [u8; 16],
    body: DbMarketBody,
) {
    let req = DbMarketReq {
        conn,
        req_id: 0,
        account_name,
        char_name: [0u8; 16],
        village: 0,
        tax_pct: 0,
        body,
    };
    if let Some(pkt) = req.encode(ctx.sess.world.state.current_time) {
        sink.on_db_send_packet(&pkt);
    }
}

fn try_give_item_to_carry(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize, item: Item) -> bool {
    let stackable = is_market_stackable(&item, ctx.sess.world.item_list);
    if stackable {
        let mut modified = Vec::new();
        if stack_item_in_carry(&mut ctx.sess.world.mobs[conn].mob.carry, &item, &mut modified).is_some() {
            for slot in modified {
                let placed = ctx.sess.world.mobs[conn].mob.carry[slot];
                if ctx.sess.world.use_soa
                    && let Some(soa) = ctx.slot_soa.as_deref_mut()
                {
                    soa.set_carry_occupied(conn, slot, placed.index != 0);
                }
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &placed));
            }
            return true;
        }
    }
    let Some(slot) = find_free_carry_slot(&ctx.sess.world.mobs[conn].mob.carry) else {
        return false;
    };
    ctx.sess.world.mobs[conn].mob.carry[slot] = item;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref_mut()
    {
        soa.set_carry_occupied(conn, slot, item.index != 0);
    }
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &item));
    true
}

/// Handles `DB_MARKET_RESP` (`0x04F3`) coming back from `DBSrv`.
pub fn exec_db_market_resp(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, raw: &[u8]) {
    let Some(resp) = DbMarketResp::decode(raw) else {
        return;
    };
    let conn = usize::from(resp.conn);
    let same_online_user = conn > 0
        && conn < MAX_USER
        && conn < ctx.sess.world.users.len()
        && ctx.sess.world.users[conn].mode == USER_PLAY
        && cstr_bytes(&ctx.sess.world.users[conn].account_name) == cstr_bytes(&resp.account_name);

    if same_online_user && !resp.sub_op.is_read_only() && resp.sub_op != MarketSubOp::MyDashboard {
        ctx.sess.world.users[conn].market_op_inflight = false;
    }

    // 1. Always credit city guild tax on completed sales (even if buyer disconnected right after).
    if resp.status == MarketStatus::Ok && resp.tax_paid > 0 {
        credit_city_guild_tax(ctx, resp.village, resp.tax_paid);
    }

    let mut final_status = resp.status;

    // 2. Apply authoritative RAM side effects or zero-loss rollbacks.
    match (resp.sub_op, resp.status) {
        (MarketSubOp::ClaimDelivery, MarketStatus::Ok) => {
            if same_online_user && try_give_item_to_carry(ctx, sink, conn, resp.aux_item) {
                save_user(ctx.sess, sink, conn, 1);
            } else {
                // Inventory became full or player disconnected mid-flight -> atomically unclaim!
                send_db_recovery(
                    ctx,
                    sink,
                    resp.conn,
                    resp.account_name,
                    DbMarketBody::UnclaimDelivery {
                        delivery_id: resp.aux_delivery_id,
                    },
                );
                final_status = MarketStatus::InventoryFull;
            }
        }
        (MarketSubOp::WithdrawGold, MarketStatus::Ok) => {
            let amt = resp.aux_gold;
            let mut delivered = false;
            if same_online_user && amt > 0 {
                match resp.aux_source {
                    0 => {
                        let cur = i64::from(ctx.sess.world.mobs[conn].mob.coin);
                        if cur + amt <= SHARED_MAX_COIN_CAP {
                            ctx.sess.world.mobs[conn].mob.coin = (cur + amt) as i32;
                            ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                            delivered = true;
                        }
                    }
                    1 => {
                        let cur = i64::from(ctx.sess.world.users[conn].coin);
                        if cur + amt <= SHARED_MAX_COIN_CAP {
                            ctx.sess.world.users[conn].coin = (cur + amt) as i32;
                            ctx.sess.world.with_dispatch(|w| send_cargo_coin(w, sink, conn));
                            delivered = true;
                        }
                    }
                    _ => {}
                }
            }
            if delivered {
                save_user(ctx.sess, sink, conn, 1);
            } else {
                send_db_recovery(
                    ctx,
                    sink,
                    resp.conn,
                    resp.account_name,
                    DbMarketBody::RefundToWallet { amount: amt },
                );
                final_status = MarketStatus::CoinCap;
            }
        }
        (MarketSubOp::CreateListing | MarketSubOp::FillBuyOrder, st) if st != MarketStatus::Ok => {
            let mut dirty = false;
            // Restore removed item (or push to market_deliveries if disconnected/full).
            if resp.aux_item.index > 0 {
                let restored = same_online_user && try_give_item_to_carry(ctx, sink, conn, resp.aux_item);
                if restored {
                    dirty = true;
                } else {
                    send_db_recovery(
                        ctx,
                        sink,
                        resp.conn,
                        resp.account_name,
                        DbMarketBody::RefundItemToDelivery {
                            item: resp.aux_item,
                            quantity: resp.aux_qty.max(1),
                        },
                    );
                }
            }
            // Refund listing fee if CreateListing failed.
            if resp.aux_gold > 0 {
                if same_online_user
                    && i64::from(ctx.sess.world.mobs[conn].mob.coin) + resp.aux_gold <= SHARED_MAX_COIN_CAP
                {
                    ctx.sess.world.mobs[conn].mob.coin += resp.aux_gold as i32;
                    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                    dirty = true;
                } else {
                    send_db_recovery(
                        ctx,
                        sink,
                        resp.conn,
                        resp.account_name,
                        DbMarketBody::RefundToWallet { amount: resp.aux_gold },
                    );
                }
            }
            if dirty && same_online_user {
                save_user(ctx.sess, sink, conn, 1);
            }
        }
        (MarketSubOp::BuyListing | MarketSubOp::CreateBuyOrder | MarketSubOp::DepositGold, st)
            if st != MarketStatus::Ok && resp.aux_gold > 0 =>
        {
            let mut refunded_ram = false;
            if same_online_user {
                if resp.sub_op == MarketSubOp::DepositGold && resp.aux_source == 1 {
                    let cur = i64::from(ctx.sess.world.users[conn].coin);
                    if cur + resp.aux_gold <= SHARED_MAX_COIN_CAP {
                        ctx.sess.world.users[conn].coin = (cur + resp.aux_gold) as i32;
                        ctx.sess.world.with_dispatch(|w| send_cargo_coin(w, sink, conn));
                        refunded_ram = true;
                    }
                } else {
                    let cur = i64::from(ctx.sess.world.mobs[conn].mob.coin);
                    if cur + resp.aux_gold <= SHARED_MAX_COIN_CAP {
                        ctx.sess.world.mobs[conn].mob.coin = (cur + resp.aux_gold) as i32;
                        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
                        refunded_ram = true;
                    }
                }
            }
            if refunded_ram {
                save_user(ctx.sess, sink, conn, 1);
            } else {
                send_db_recovery(
                    ctx,
                    sink,
                    resp.conn,
                    resp.account_name,
                    DbMarketBody::RefundToWallet { amount: resp.aux_gold },
                );
            }
        }
        _ => {}
    }

    // 3. Forward MSG_MarketResp to client if still online.
    if same_online_user
        && let Some(pkt) = encode_client_market_resp(
            resp.conn,
            ctx.sess.world.state.current_time,
            resp.sub_op,
            final_status,
            resp.tax_pct,
            resp.req_id,
            resp.wallet_balance,
            &resp.client_body,
        )
    {
        let _ = sink.send_one_message(conn, &pkt);
    }
}

/// Handles `DB_MARKET_NOTIFY` (`0x04F4`): sends a live chat message + UI refresh push to an online player.
pub fn exec_db_market_notify(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, raw: &[u8]) {
    let Some(n) = DbMarketNotify::decode(raw) else {
        return;
    };
    let conn = usize::from(n.conn);
    if conn == 0
        || conn >= MAX_USER
        || conn >= ctx.sess.world.users.len()
        || ctx.sess.world.users[conn].mode != USER_PLAY
        || cstr_bytes(&ctx.sess.world.users[conn].account_name) != cstr_bytes(&n.account_name)
    {
        return;
    }

    let fallback_name = format!("Item #{}", n.item_index);
    let item_name_cp1252: Vec<u8> = ctx
        .sess
        .world
        .item_list
        .get(i32::from(n.item_index))
        .map(|e| {
            e.name_bytes()
                .iter()
                .map(|&b| if b == b'_' { b' ' } else { b })
                .collect::<Vec<u8>>()
        })
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| fallback_name.into_bytes());
    let sanc_str = if n.sanc > 0 {
        format!(" +{}", n.sanc)
    } else {
        String::new()
    };
    let gold_str = format_gold_pt(n.amount_gold);

    let mut msg = Vec::with_capacity(128);
    if n.kind == 0 {
        msg.extend_from_slice(format!("[Mercado] Vendeu {}x ", n.quantity).as_bytes());
        msg.extend_from_slice(&item_name_cp1252);
        msg.extend_from_slice(format!("{sanc_str} por {gold_str} Gold (liq. no Cofre)!").as_bytes());
    } else {
        msg.extend_from_slice(format!("[Mercado] Ordem atendida: {}x ", n.quantity).as_bytes());
        msg.extend_from_slice(&item_name_cp1252);
        msg.extend_from_slice(format!(" ({gold_str} Gold) pronta em Resgates!").as_bytes());
    }
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &msg));

    let push_body = encode_notify_push_body(n.kind, n.sanc, n.item_index, n.quantity, n.amount_gold);
    if let Some(pkt) = encode_client_market_resp(
        n.conn,
        ctx.sess.world.state.current_time,
        MarketSubOp::NotifyPush,
        MarketStatus::Ok,
        MARKET_DEFAULT_TAX_PCT,
        0,
        n.wallet_balance,
        &push_body,
    ) {
        let _ = sink.send_one_message(conn, &pkt);
    }
}
