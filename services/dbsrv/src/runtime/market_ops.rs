//! Async PostgreSQL execution of Mercado Global Offline packets (`DB_MARKET_REQ` / `DB_MARKET_RESP` / `DB_MARKET_NOTIFY`).

use chrono::{DateTime, Utc};
use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;
use dbsrv_core::protocol::market_wire::{
    BuyOrderWire, DbMarketBody, DbMarketNotify, DbMarketReq, DbMarketResp, DeliveryWire, ItemFilterWire, ListingWire,
    MARKET_PAGE_SIZE, MarketStatus, SaleHistoryWire, copy_fixed_name, encode_browse_buy_orders_body,
    encode_browse_listings_body, encode_dashboard_body, encode_mutation_ack_body, encode_price_stats_body,
};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use w2db::market::{
    self, BrowseFilter, BuyListingOutcome, CancelBuyOrderOutcome, CancelListingOutcome, CreateBuyOrderInput,
    CreateBuyOrderOutcome, CreateListingInput, CreateListingOutcome, FillBuyOrderOutcome, MarketSort, StatFilterKind,
};

use super::async_ops::{AccountExecutor, DbCompletion};
use crate::state::DbServerState;
use crate::storage::PgStore;
use crate::wire::{read_cstr, write_upper_cstr};

/// Counterparty notification resolved asynchronously and dispatched on the `DBSrv` event loop.
#[derive(Debug, Clone)]
pub struct MarketNotifyPending {
    pub target_account_name: String,
    pub kind: u8,
    pub sanc: u8,
    pub item_index: i16,
    pub quantity: u16,
    pub amount_gold: i64,
    pub wallet_balance: i64,
}

fn effects_from_item(item: Item) -> [i16; 6] {
    [
        i16::from(item.effects[0].effect),
        i16::from(item.effects[0].value),
        i16::from(item.effects[1].effect),
        i16::from(item.effects[1].value),
        i16::from(item.effects[2].effect),
        i16::from(item.effects[2].value),
    ]
}

fn item_from_effects(item_index: i16, ef: [i16; 6]) -> Item {
    Item::new(
        item_index,
        [
            ItemEffect {
                effect: ef[0].clamp(0, 255) as u8,
                value: ef[1].clamp(0, 255) as u8,
            },
            ItemEffect {
                effect: ef[2].clamp(0, 255) as u8,
                value: ef[3].clamp(0, 255) as u8,
            },
            ItemEffect {
                effect: ef[4].clamp(0, 255) as u8,
                value: ef[5].clamp(0, 255) as u8,
            },
        ],
    )
}

fn secs_until(ts: DateTime<Utc>, now: DateTime<Utc>) -> u32 {
    let diff = (ts - now).num_seconds();
    if diff <= 0 {
        0
    } else {
        diff.min(i64::from(u32::MAX)) as u32
    }
}

fn secs_since(ts: DateTime<Utc>, now: DateTime<Utc>) -> u32 {
    let diff = (now - ts).num_seconds();
    if diff <= 0 {
        0
    } else {
        diff.min(i64::from(u32::MAX)) as u32
    }
}

fn to_listing_wire(r: &market::ListingRow, now: DateTime<Utc>) -> ListingWire {
    ListingWire {
        id: r.id,
        item: item_from_effects(r.item_index, r.effects),
        sanc: r.sanc.clamp(0, 15) as u8,
        grade: r.grade.clamp(0, 15) as u8,
        category: r.category.clamp(0, 15) as u8,
        is_stackable: r.is_stackable,
        quantity_left: r.quantity_left.clamp(0, i32::from(u16::MAX)) as u16,
        unit_price: r.unit_price,
        expires_in_secs: secs_until(r.expires_at, now),
        seller_name: copy_fixed_name(&r.seller_name),
    }
}

fn to_buy_order_wire(r: &market::BuyOrderRow, now: DateTime<Utc>) -> BuyOrderWire {
    BuyOrderWire {
        id: r.id,
        item_index: r.item_index,
        category: r.category.clamp(0, 15) as u8,
        quantity: r.quantity.clamp(0, i32::from(u16::MAX)) as u16,
        quantity_filled: r.quantity_filled.clamp(0, i32::from(u16::MAX)) as u16,
        unit_price: r.unit_price,
        expires_in_secs: secs_until(r.expires_at, now),
        buyer_name: copy_fixed_name(&r.buyer_name),
    }
}

fn to_delivery_wire(r: &market::DeliveryRow, now: DateTime<Utc>) -> DeliveryWire {
    let kind = match r.source_kind.as_str() {
        "purchase" => 0,
        "buy_order" => 1,
        "cancel" => 2,
        _ => 3,
    };
    DeliveryWire {
        id: r.id,
        item: item_from_effects(r.item_index, r.effects),
        quantity: r.quantity.clamp(0, i32::from(u16::MAX)) as u16,
        source_kind: kind,
        age_secs: secs_since(r.created_at, now),
    }
}

fn to_sale_history_wire(r: &market::SaleHistoryRow, viewer_account_id: Option<i64>, now: DateTime<Utc>) -> SaleHistoryWire {
    let mut flags = 0u8;
    if r.kind == "buy_order" {
        flags |= 1 << 0;
    }
    if viewer_account_id.is_some_and(|id| id == r.seller_account_id) {
        flags |= 1 << 1;
    }
    SaleHistoryWire {
        item_index: r.item_index,
        sanc: r.sanc.clamp(0, 15) as u8,
        flags,
        quantity: r.quantity.clamp(0, i32::from(u16::MAX)) as u16,
        unit_price: r.unit_price,
        total_price: r.total_price,
        age_secs: secs_since(r.sold_at, now),
    }
}

fn base_resp(req: &DbMarketReq, status: MarketStatus, wallet_balance: i64, client_body: Vec<u8>) -> DbMarketResp {
    DbMarketResp {
        conn: req.conn,
        req_id: req.req_id,
        sub_op: req.body.sub_op(),
        status,
        account_name: req.account_name,
        village: req.village,
        tax_pct: req.tax_pct,
        tax_paid: 0,
        wallet_balance,
        aux_gold: 0,
        aux_source: 0,
        aux_slot: 0,
        aux_item: Item::empty(),
        aux_qty: 0,
        aux_delivery_id: 0,
        client_body,
    }
}

/// Dispatches an incoming `DB_MARKET_REQ` (`0x08F2`) packet off the event loop.
/// Read-only browse/stats run immediately on Tokio; mutations and dashboard queries run on the
/// account's FIFO worker so they strictly follow any preceding `DB_SAVE_MOB`.
pub fn dispatch_market_req_pg(executor: &mut AccountExecutor, tm_conn: usize, buf: &[u8]) -> bool {
    let Some(req) = DbMarketReq::decode(buf) else {
        return true;
    };
    let pg = executor.pg().clone();
    let done_tx = executor.done_tx();
    let acc_str = read_cstr(&req.account_name);
    let is_ro = req.body.sub_op().is_read_only();

    let fut = async move {
        let (resp, notify, logs) = execute_market_req(&pg, req).await;
        let _ = done_tx.send(DbCompletion::MarketResp {
            conn: tm_conn,
            resp,
            notify,
            logs,
        });
    };

    if is_ro {
        tokio::spawn(fut);
    } else {
        executor.enqueue(&acc_str, fut);
    }
    true
}

/// Applies a completed market operation on the single-threaded `DBSrv` event loop:
/// sends `DB_MARKET_RESP` to the requesting `TMSrv` and, if applicable, emits `DB_MARKET_NOTIFY`
/// to whichever `TMSrv` channel hosts the online counterparty account.
pub fn apply_market_completion(
    state: &mut DbServerState,
    tm_conn: usize,
    resp: Option<DbMarketResp>,
    notify: Option<MarketNotifyPending>,
    logs: Vec<(String, String)>,
) {
    state.push_store_logs(logs);
    if let Some(r) = resp
        && let Some(pkt) = r.encode(0)
    {
        state.send_tmsrv(tm_conn, pkt);
    }
    if let Some(n) = notify {
        let upper_fixed = write_upper_cstr::<ACCOUNTNAME_LENGTH>(n.target_account_name.as_bytes());
        if let Some(idx) = state.sessions.find_by_account(&upper_fixed) {
            let (target_tm, target_user) = idx.server_and_user();
            let target_acc = state
                .sessions
                .get(idx)
                .map(|s| s.file.info.account_name)
                .unwrap_or(upper_fixed);
            let wire = DbMarketNotify {
                conn: target_user as u16,
                account_name: target_acc,
                kind: n.kind,
                sanc: n.sanc,
                item_index: n.item_index,
                quantity: n.quantity,
                amount_gold: n.amount_gold,
                wallet_balance: n.wallet_balance,
            };
            if let Some(pkt) = wire.encode(0) {
                state.send_tmsrv(target_tm, pkt);
            }
        }
    }
}

async fn execute_market_req(
    pg: &PgStore,
    req: DbMarketReq,
) -> (Option<DbMarketResp>, Option<MarketNotifyPending>, Vec<(String, String)>) {
    let pool = pg.pool();
    let acc_str = read_cstr(&req.account_name);
    let char_str = read_cstr(&req.char_name);
    let now = Utc::now();
    let mut logs = Vec::new();

    // Read-only browse/stats do not require account_id lookup.
    match &req.body {
        DbMarketBody::BrowseListings {
            category,
            grade,
            min_sanc,
            stat_kind,
            stat_min,
            max_price,
            sort,
            page,
            items,
        } => {
            let item_indices = match items {
                ItemFilterWire::All => None,
                ItemFilterWire::EmptyMatch => Some(Vec::new()),
                ItemFilterWire::Ids(ids) => Some(ids.clone()),
            };
            let filter = BrowseFilter {
                item_indices,
                category: (*category >= 0).then_some(i16::from(*category)),
                grade: (*grade > 0).then_some(i16::from(*grade)),
                min_sanc: (*min_sanc >= 0).then_some(i16::from(*min_sanc)),
                max_price: (*max_price > 0).then_some(*max_price),
                stat_kind: StatFilterKind::from_u8(*stat_kind),
                stat_min: *stat_min,
                sort: MarketSort::from_u8(*sort),
                page: i64::from(*page),
                page_size: MARKET_PAGE_SIZE as i64,
            };
            match market::browse_listings(pool, &filter).await {
                Ok(pg_res) => {
                    let wire_rows: Vec<ListingWire> = pg_res.rows.iter().map(|r| to_listing_wire(r, now)).collect();
                    let body = encode_browse_listings_body(
                        pg_res.total.clamp(0, i64::from(u32::MAX)) as u32,
                        *page,
                        &wire_rows,
                    );
                    return (Some(base_resp(&req, MarketStatus::Ok, -1, body)), None, logs);
                }
                Err(e) => {
                    logs.push((format!("err,market browse_listings: {e}"), acc_str));
                    return (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs);
                }
            }
        }
        DbMarketBody::BrowseBuyOrders { category, page, items } => {
            let item_indices = match items {
                ItemFilterWire::All => None,
                ItemFilterWire::EmptyMatch => Some(Vec::new()),
                ItemFilterWire::Ids(ids) => Some(ids.clone()),
            };
            match market::browse_buy_orders(
                pool,
                item_indices.as_deref(),
                (*category >= 0).then_some(i16::from(*category)),
                i64::from(*page),
                MARKET_PAGE_SIZE as i64,
            )
            .await
            {
                Ok(pg_res) => {
                    let wire_rows: Vec<BuyOrderWire> = pg_res.rows.iter().map(|r| to_buy_order_wire(r, now)).collect();
                    let body = encode_browse_buy_orders_body(
                        pg_res.total.clamp(0, i64::from(u32::MAX)) as u32,
                        *page,
                        &wire_rows,
                    );
                    return (Some(base_resp(&req, MarketStatus::Ok, -1, body)), None, logs);
                }
                Err(e) => {
                    logs.push((format!("err,market browse_buy_orders: {e}"), acc_str));
                    return (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs);
                }
            }
        }
        DbMarketBody::ItemPriceStats { item_index, sanc_opt } => {
            let sanc = (*sanc_opt >= 0).then_some(i16::from(*sanc_opt));
            match market::item_price_stats(pool, *item_index, sanc).await {
                Ok(st) => {
                    let recent: Vec<SaleHistoryWire> = st
                        .recent_sales
                        .iter()
                        .map(|r| to_sale_history_wire(r, None, now))
                        .collect();
                    let body = encode_price_stats_body(
                        st.item_index,
                        *sanc_opt,
                        st.lowest_active_price.unwrap_or(0),
                        st.active_listing_count.clamp(0, i64::from(u32::MAX)) as u32,
                        st.highest_buy_order_price.unwrap_or(0),
                        st.highest_buy_order_id.unwrap_or(0),
                        st.highest_buy_order_remaining.max(0) as u32,
                        st.avg_price_7d.unwrap_or(0),
                        st.avg_price_30d.unwrap_or(0),
                        st.volume_7d.clamp(0, i64::from(u32::MAX)) as u32,
                        &recent,
                    );
                    return (Some(base_resp(&req, MarketStatus::Ok, -1, body)), None, logs);
                }
                Err(e) => {
                    logs.push((format!("err,market item_price_stats: {e}"), acc_str));
                    return (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs);
                }
            }
        }
        _ => {}
    }

    // Account-scoped operations require resolving `account_id`.
    let account_id = match market::account_id_by_name(pool, acc_str.as_bytes()).await {
        Ok(Some(id)) => id,
        Ok(None) => {
            logs.push((format!("err,market account not found: {acc_str}"), acc_str));
            return (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs);
        }
        Err(e) => {
            logs.push((format!("err,market account lookup: {e}"), acc_str));
            return (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs);
        }
    };

    match &req.body {
        DbMarketBody::MyDashboard => match market::account_dashboard(pool, account_id).await {
            Ok(d) => {
                let listings: Vec<ListingWire> = d.listings.iter().map(|r| to_listing_wire(r, now)).collect();
                let orders: Vec<BuyOrderWire> = d.buy_orders.iter().map(|r| to_buy_order_wire(r, now)).collect();
                let deliveries: Vec<DeliveryWire> = d.deliveries.iter().map(|r| to_delivery_wire(r, now)).collect();
                let history: Vec<SaleHistoryWire> = d
                    .recent_history
                    .iter()
                    .map(|r| to_sale_history_wire(r, Some(account_id), now))
                    .collect();
                let body = encode_dashboard_body(&listings, &orders, &deliveries, &history);
                (Some(base_resp(&req, MarketStatus::Ok, d.wallet_balance, body)), None, logs)
            }
            Err(e) => {
                logs.push((format!("err,market dashboard: {e}"), acc_str));
                (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs)
            }
        },
        DbMarketBody::CreateListing {
            item,
            category,
            grade,
            is_stackable,
            quantity,
            unit_price,
            duration_hours,
            source,
            slot,
            fee_paid,
        } => {
            let serial = if *is_stackable {
                None
            } else {
                pg.take_departed_serial(&acc_str, *item)
            };
            let res = market::create_listing(
                pool,
                CreateListingInput {
                    seller_account_id: account_id,
                    seller_name: char_str,
                    item_serial: serial,
                    item_index: item.index,
                    effects: effects_from_item(*item),
                    category: *category,
                    grade: *grade,
                    is_stackable: *is_stackable,
                    quantity: i32::from(*quantity),
                    unit_price: *unit_price,
                    duration_hours: i32::from(*duration_hours),
                },
            )
            .await;
            match res {
                Ok(CreateListingOutcome::Created { listing_id }) => {
                    let bal = market::wallet_balance(pool, account_id).await.unwrap_or(-1);
                    logs.push((
                        format!(
                            "market,list id={listing_id} item={} qty={} unit={unit_price} fee={fee_paid}",
                            item.index, quantity
                        ),
                        acc_str,
                    ));
                    let body = encode_mutation_ack_body(listing_id, *unit_price * i64::from(*quantity), i64::from(*fee_paid));
                    (Some(base_resp(&req, MarketStatus::Ok, bal, body)), None, logs)
                }
                Ok(CreateListingOutcome::LimitReached { .. }) => {
                    let mut r = base_resp(&req, MarketStatus::LimitReached, -1, Vec::new());
                    r.aux_gold = i64::from(*fee_paid);
                    r.aux_source = *source;
                    r.aux_slot = *slot;
                    r.aux_item = *item;
                    r.aux_qty = *quantity;
                    (Some(r), None, logs)
                }
                Ok(CreateListingOutcome::InvalidParams) => {
                    let mut r = base_resp(&req, MarketStatus::InvalidParams, -1, Vec::new());
                    r.aux_gold = i64::from(*fee_paid);
                    r.aux_source = *source;
                    r.aux_slot = *slot;
                    r.aux_item = *item;
                    r.aux_qty = *quantity;
                    (Some(r), None, logs)
                }
                Err(e) => {
                    logs.push((format!("err,market create_listing: {e}"), acc_str));
                    (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs)
                }
            }
        }
        DbMarketBody::BuyListing {
            listing_id,
            quantity,
            extra_deposit,
        } => {
            let tax_pct = i64::from(req.tax_pct);
            match market::buy_listing(pool, account_id, *listing_id, i32::from(*quantity), *extra_deposit, tax_pct)
                .await
            {
                Ok(BuyListingOutcome::Bought {
                    listing_id,
                    seller_account_id,
                    item_index,
                    sanc,
                    quantity,
                    total_price,
                    tax_paid,
                    seller_net,
                    delivery_id,
                    buyer_wallet_balance,
                    ..
                }) => {
                    logs.push((
                        format!(
                            "market,buy listing={listing_id} item={item_index} qty={quantity} total={total_price} tax={tax_paid}"
                        ),
                        acc_str,
                    ));
                    let mut notify = None;
                    if let Ok(Some(seller_acc)) = market::account_name_by_id(pool, seller_account_id).await {
                        let seller_bal = market::wallet_balance(pool, seller_account_id).await.unwrap_or(-1);
                        notify = Some(MarketNotifyPending {
                            target_account_name: seller_acc,
                            kind: 0,
                            sanc: sanc.clamp(0, 15) as u8,
                            item_index,
                            quantity: quantity.clamp(0, i32::from(u16::MAX)) as u16,
                            amount_gold: seller_net,
                            wallet_balance: seller_bal,
                        });
                    }
                    let body = encode_mutation_ack_body(delivery_id, total_price, tax_paid);
                    let mut r = base_resp(&req, MarketStatus::Ok, buyer_wallet_balance, body);
                    r.tax_paid = tax_paid;
                    (Some(r), notify, logs)
                }
                Ok(BuyListingOutcome::NotFoundOrSold) => {
                    let mut r = base_resp(&req, MarketStatus::NotFound, -1, Vec::new());
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Ok(BuyListingOutcome::CannotBuyOwn) => {
                    let mut r = base_resp(&req, MarketStatus::CannotSelf, -1, Vec::new());
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Ok(BuyListingOutcome::InvalidQuantity) => {
                    let mut r = base_resp(&req, MarketStatus::InvalidParams, -1, Vec::new());
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Ok(BuyListingOutcome::InsufficientFunds { required, available }) => {
                    let body = encode_mutation_ack_body(0, required, available);
                    let mut r = base_resp(&req, MarketStatus::InsufficientFunds, -1, body);
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Err(e) => {
                    logs.push((format!("err,market buy_listing: {e}"), acc_str));
                    (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs)
                }
            }
        }
        DbMarketBody::CancelListing { listing_id } => {
            match market::cancel_listing(pool, account_id, *listing_id).await {
                Ok(CancelListingOutcome::Cancelled { delivery_id }) => {
                    let bal = market::wallet_balance(pool, account_id).await.unwrap_or(-1);
                    let body = encode_mutation_ack_body(delivery_id, 0, 0);
                    (Some(base_resp(&req, MarketStatus::Ok, bal, body)), None, logs)
                }
                Ok(CancelListingOutcome::NotFoundOrInactive) => (
                    Some(base_resp(&req, MarketStatus::NotFound, -1, Vec::new())),
                    None,
                    logs,
                ),
                Err(e) => {
                    logs.push((format!("err,market cancel_listing: {e}"), acc_str));
                    (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs)
                }
            }
        }
        DbMarketBody::CreateBuyOrder {
            item_index,
            category,
            quantity,
            unit_price,
            duration_hours,
            extra_deposit,
        } => {
            let res = market::create_buy_order(
                pool,
                CreateBuyOrderInput {
                    buyer_account_id: account_id,
                    buyer_name: char_str,
                    item_index: *item_index,
                    category: *category,
                    quantity: i32::from(*quantity),
                    unit_price: *unit_price,
                    duration_hours: i32::from(*duration_hours),
                    extra_deposit: *extra_deposit,
                },
            )
            .await;
            match res {
                Ok(CreateBuyOrderOutcome::Created {
                    order_id,
                    escrow_total,
                    wallet_balance,
                }) => {
                    logs.push((
                        format!(
                            "market,buy_order id={order_id} item={item_index} qty={quantity} unit={unit_price} escrow={escrow_total}"
                        ),
                        acc_str,
                    ));
                    let body = encode_mutation_ack_body(order_id, escrow_total, 0);
                    (Some(base_resp(&req, MarketStatus::Ok, wallet_balance, body)), None, logs)
                }
                Ok(CreateBuyOrderOutcome::LimitReached { .. }) => {
                    let mut r = base_resp(&req, MarketStatus::LimitReached, -1, Vec::new());
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Ok(CreateBuyOrderOutcome::InvalidParams) => {
                    let mut r = base_resp(&req, MarketStatus::InvalidParams, -1, Vec::new());
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Ok(CreateBuyOrderOutcome::InsufficientFunds { required, available }) => {
                    let body = encode_mutation_ack_body(0, required, available);
                    let mut r = base_resp(&req, MarketStatus::InsufficientFunds, -1, body);
                    r.aux_gold = *extra_deposit;
                    (Some(r), None, logs)
                }
                Err(e) => {
                    logs.push((format!("err,market create_buy_order: {e}"), acc_str));
                    (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs)
                }
            }
        }
        DbMarketBody::FillBuyOrder {
            order_id,
            item,
            quantity,
            source,
            slot,
        } => {
            let tax_pct = i64::from(req.tax_pct);
            match market::fill_buy_order(
                pool,
                account_id,
                *order_id,
                None,
                item.index,
                effects_from_item(*item),
                i32::from(*quantity),
                tax_pct,
            )
            .await
            {
                Ok(FillBuyOrderOutcome::Filled {
                    order_id,
                    buyer_account_id,
                    item_index,
                    quantity,
                    total_price,
                    tax_paid,
                    seller_net,
                    seller_wallet_balance,
                    ..
                }) => {
                    logs.push((
                        format!(
                            "market,fill_order order={order_id} item={item_index} qty={quantity} total={total_price} tax={tax_paid}"
                        ),
                        acc_str,
                    ));
                    let mut notify = None;
                    if let Ok(Some(buyer_acc)) = market::account_name_by_id(pool, buyer_account_id).await {
                        notify = Some(MarketNotifyPending {
                            target_account_name: buyer_acc,
                            kind: 1,
                            sanc: 0,
                            item_index,
                            quantity: quantity.clamp(0, i32::from(u16::MAX)) as u16,
                            amount_gold: total_price,
                            wallet_balance: -1,
                        });
                    }
                    let body = encode_mutation_ack_body(order_id, seller_net, tax_paid);
                    let mut r = base_resp(&req, MarketStatus::Ok, seller_wallet_balance, body);
                    r.tax_paid = tax_paid;
                    (Some(r), notify, logs)
                }
                Ok(other) => {
                    let st = match other {
                        FillBuyOrderOutcome::NotFoundOrFilled => MarketStatus::NotFound,
                        FillBuyOrderOutcome::CannotFillOwn => MarketStatus::CannotSelf,
                        FillBuyOrderOutcome::ItemMismatch => MarketStatus::ItemMismatch,
                        FillBuyOrderOutcome::InvalidQuantity => MarketStatus::InvalidParams,
                        FillBuyOrderOutcome::Filled { .. } => MarketStatus::Ok,
                    };
                    let mut r = base_resp(&req, st, -1, Vec::new());
                    r.aux_source = *source;
                    r.aux_slot = *slot;
                    r.aux_item = *item;
                    r.aux_qty = *quantity;
                    (Some(r), None, logs)
                }
                Err(e) => {
                    logs.push((format!("err,market fill_buy_order: {e}"), acc_str));
                    (build_error_rollback_resp(&req, MarketStatus::DbError), None, logs)
                }
            }
        }
        DbMarketBody::CancelBuyOrder { order_id } => {
            match market::cancel_buy_order(pool, account_id, *order_id).await {
                Ok(CancelBuyOrderOutcome::Cancelled { refunded, wallet_balance }) => {
                    let body = encode_mutation_ack_body(*order_id, refunded, 0);
                    (Some(base_resp(&req, MarketStatus::Ok, wallet_balance, body)), None, logs)
                }
                Ok(CancelBuyOrderOutcome::NotFoundOrInactive) => (
                    Some(base_resp(&req, MarketStatus::NotFound, -1, Vec::new())),
                    None,
                    logs,
                ),
                Err(e) => {
                    logs.push((format!("err,market cancel_buy_order: {e}"), acc_str));
                    (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs)
                }
            }
        }
        DbMarketBody::ClaimDelivery { delivery_id } => {
            match market::claim_delivery(pool, account_id, *delivery_id).await {
                Ok(Some(claimed)) => {
                    let bal = market::wallet_balance(pool, account_id).await.unwrap_or(-1);
                    let item = item_from_effects(claimed.item_index, claimed.effects);
                    let body = encode_mutation_ack_body(claimed.id, i64::from(claimed.quantity), 0);
                    let mut r = base_resp(&req, MarketStatus::Ok, bal, body);
                    r.aux_item = item;
                    r.aux_qty = claimed.quantity.clamp(1, i32::from(u16::MAX)) as u16;
                    r.aux_delivery_id = claimed.id;
                    (Some(r), None, logs)
                }
                Ok(None) => (
                    Some(base_resp(&req, MarketStatus::NotFound, -1, Vec::new())),
                    None,
                    logs,
                ),
                Err(e) => {
                    logs.push((format!("err,market claim_delivery: {e}"), acc_str));
                    (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs)
                }
            }
        }
        DbMarketBody::DepositGold { source, amount } => {
            match market::wallet_deposit(pool, account_id, *amount).await {
                Ok(bal) => {
                    let body = encode_mutation_ack_body(0, *amount, 0);
                    (Some(base_resp(&req, MarketStatus::Ok, bal, body)), None, logs)
                }
                Err(e) => {
                    logs.push((format!("err,market wallet_deposit: {e}"), acc_str));
                    let mut r = base_resp(&req, MarketStatus::DbError, -1, Vec::new());
                    r.aux_gold = *amount;
                    r.aux_source = *source;
                    (Some(r), None, logs)
                }
            }
        }
        DbMarketBody::WithdrawGold { dest, amount } => {
            match market::wallet_withdraw(pool, account_id, *amount).await {
                Ok(Some(bal)) => {
                    let body = encode_mutation_ack_body(0, *amount, 0);
                    let mut r = base_resp(&req, MarketStatus::Ok, bal, body);
                    r.aux_gold = *amount;
                    r.aux_source = *dest;
                    (Some(r), None, logs)
                }
                Ok(None) => (
                    Some(base_resp(&req, MarketStatus::InsufficientFunds, -1, Vec::new())),
                    None,
                    logs,
                ),
                Err(e) => {
                    logs.push((format!("err,market wallet_withdraw: {e}"), acc_str));
                    (Some(base_resp(&req, MarketStatus::DbError, -1, Vec::new())), None, logs)
                }
            }
        }
        // Internal fire-and-forget rollback ops (never send a response back to TMSrv).
        DbMarketBody::UnclaimDelivery { delivery_id } => {
            if let Err(e) = market::unclaim_delivery(pool, account_id, *delivery_id).await {
                logs.push((format!("err,market unclaim_delivery({delivery_id}): {e}"), acc_str));
            }
            (None, None, logs)
        }
        DbMarketBody::RefundToWallet { amount } => {
            if *amount > 0
                && let Err(e) = market::wallet_deposit(pool, account_id, *amount).await
            {
                logs.push((format!("err,market refund_to_wallet({amount}): {e}"), acc_str));
            }
            (None, None, logs)
        }
        DbMarketBody::RefundItemToDelivery { item, quantity } => {
            if let Err(e) = market::insert_refund_delivery(
                pool,
                account_id,
                item.index,
                effects_from_item(*item),
                i32::from(*quantity),
            )
            .await
            {
                logs.push((
                    format!("err,market refund_item_to_delivery({}): {e}", item.index),
                    acc_str,
                ));
            }
            (None, None, logs)
        }
        DbMarketBody::BrowseListings { .. }
        | DbMarketBody::BrowseBuyOrders { .. }
        | DbMarketBody::ItemPriceStats { .. } => unreachable!(),
    }
}

fn build_error_rollback_resp(req: &DbMarketReq, status: MarketStatus) -> Option<DbMarketResp> {
    if matches!(
        req.body,
        DbMarketBody::UnclaimDelivery { .. }
            | DbMarketBody::RefundToWallet { .. }
            | DbMarketBody::RefundItemToDelivery { .. }
    ) {
        return None;
    }
    let mut r = base_resp(req, status, -1, Vec::new());
    match &req.body {
        DbMarketBody::CreateListing {
            item,
            quantity,
            source,
            slot,
            fee_paid,
            ..
        } => {
            r.aux_gold = i64::from(*fee_paid);
            r.aux_source = *source;
            r.aux_slot = *slot;
            r.aux_item = *item;
            r.aux_qty = *quantity;
        }
        DbMarketBody::BuyListing { extra_deposit, .. } | DbMarketBody::CreateBuyOrder { extra_deposit, .. } => {
            r.aux_gold = *extra_deposit;
        }
        DbMarketBody::FillBuyOrder {
            item,
            quantity,
            source,
            slot,
            ..
        } => {
            r.aux_source = *source;
            r.aux_slot = *slot;
            r.aux_item = *item;
            r.aux_qty = *quantity;
        }
        DbMarketBody::DepositGold { source, amount } => {
            r.aux_gold = *amount;
            r.aux_source = *source;
        }
        _ => {}
    }
    Some(r)
}
