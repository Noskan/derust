//! Mercado Global Offline (PostgreSQL transacional):
//! - Cofre de Gold sem teto de 2G (`market_wallets`, `BIGINT`)
//! - Anúncios de venda a preço fixo com custódia anti-dupe (`market_listings`)
//! - Ordens de compra (`market_buy_orders`) com Gold em custódia
//! - Caixa de entregas atômicas (`market_deliveries`)
//! - Histórico permanente de vendas e estatísticas de preço (`market_sales_history`)

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};

use crate::store::{Result, StoreError};

/// Limites e parâmetros econômicos padrão do Mercado Global.
pub const MAX_ACTIVE_LISTINGS_PER_ACCOUNT: i64 = 20;
pub const MAX_ACTIVE_BUY_ORDERS_PER_ACCOUNT: i64 = 10;
pub const MAX_BUY_ORDER_QUANTITY: i32 = 1000;
pub const MAX_STACK_QUANTITY: i32 = 120;
pub const DEFAULT_SALES_TAX_PCT: i64 = 5;
pub const MAX_UNIT_PRICE: i64 = 1_000_000_000_000; // 1 Trilhão

// Constantes de `ItemEffect.h` usadas na indexação de atributos do mercado.
const EF_DAMAGE: i16 = 2;
const EF_AC: i16 = 3;
const EF_HP: i16 = 4;
const EF_MP: i16 = 5;
const EF_CRITICAL: i16 = 42;
const EF_SANC: i16 = 43;
const EF_HPADD: i16 = 45;
const EF_MPADD: i16 = 46;
const EF_ACADD: i16 = 53;
const EF_MAGIC: i16 = 60;
const EF_AMOUNT: i16 = 61;
const EF_DAMAGEADD: i16 = 67;
const EF_MAGICADD: i16 = 68;
const EF_HPADD2: i16 = 69;
const EF_MPADD2: i16 = 70;
const EF_CRITICAL2: i16 = 71;
const EF_ACADD2: i16 = 72;
const EF_DAMAGE2: i16 = 73;

/// Taxa de listagem desativada (apenas o imposto percentual na venda é aplicado).
#[must_use]
pub const fn listing_fee(_total_price: i64) -> i64 {
    0
}

/// Imposto de venda revertido para a guilda dona da cidade (mín. 1% quando `tax_pct > 0`).
#[must_use]
pub fn sales_tax(total_price: i64, tax_pct: i64) -> i64 {
    if total_price <= 0 || tax_pct <= 0 {
        return 0;
    }
    let pct = tax_pct.clamp(1, 20);
    let raw = ((i128::from(total_price) * i128::from(pct)) / 100) as i64;
    if raw == 0 && total_price >= 100 {
        1
    } else {
        raw.min(total_price)
    }
}

/// Decodifica a refinação real (`0..=15`) a partir do valor de `EF_SANC` (incluindo `+10..+15`
/// com tinturas `230..=253`, igual ao `BASE_GetItemSanc`).
#[must_use]
pub const fn decode_sanc(raw: i16) -> i16 {
    if raw < 0 {
        0
    } else if raw <= 9 {
        raw
    } else if raw >= 230 && raw <= 253 {
        10 + (raw - 230) / 4
    } else if raw > 253 {
        15
    } else {
        9
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtractedStats {
    pub sanc: i16,
    pub damage: i32,
    pub magic: i32,
    pub crit: i32,
    pub ac: i32,
    pub hp: i32,
    pub mp: i32,
    pub quantity: i32,
    pub has_amount_effect: bool,
}

/// Extrai atributos normalizados de `ef1..ef3` para filtros SQL instantâneos.
#[must_use]
pub fn extract_item_stats(ef: [(i16, i16); 3]) -> ExtractedStats {
    let mut out = ExtractedStats {
        quantity: 1,
        ..Default::default()
    };
    for (k, v) in ef {
        let val = i32::from(v.max(0));
        match k {
            EF_SANC => out.sanc = out.sanc.max(decode_sanc(v)),
            EF_DAMAGE | EF_DAMAGEADD | EF_DAMAGE2 => out.damage = out.damage.saturating_add(val),
            EF_MAGIC | EF_MAGICADD => out.magic = out.magic.saturating_add(val),
            EF_CRITICAL | EF_CRITICAL2 => out.crit = out.crit.saturating_add(val),
            EF_AC | EF_ACADD | EF_ACADD2 => out.ac = out.ac.saturating_add(val),
            EF_HP | EF_HPADD | EF_HPADD2 => out.hp = out.hp.saturating_add(val),
            EF_MP | EF_MPADD | EF_MPADD2 => out.mp = out.mp.saturating_add(val),
            EF_AMOUNT => {
                out.has_amount_effect = true;
                out.quantity = val.clamp(1, MAX_STACK_QUANTITY);
            }
            _ => {}
        }
    }
    out
}

/// Ajusta `EF_AMOUNT` num array `[ef1, ev1, ef2, ev2, ef3, ev3]` ao entregar quantidade parcial/empilhada.
#[must_use]
pub fn with_stack_quantity(mut ef: [i16; 6], qty: i32, is_stackable: bool) -> [i16; 6] {
    if !is_stackable {
        return ef;
    }
    let clamped = qty.clamp(1, MAX_STACK_QUANTITY) as i16;
    for slot in 0..3 {
        if ef[slot * 2] == EF_AMOUNT {
            if clamped <= 1 {
                ef[slot * 2] = 0;
                ef[slot * 2 + 1] = 0;
            } else {
                ef[slot * 2 + 1] = clamped;
            }
            return ef;
        }
    }
    if clamped > 1 {
        for slot in 0..3 {
            if ef[slot * 2] == 0 {
                ef[slot * 2] = EF_AMOUNT;
                ef[slot * 2 + 1] = clamped;
                break;
            }
        }
    }
    ef
}

async fn log_market_item_event(
    tx: &mut Transaction<'_, Postgres>,
    serial: Option<i64>,
    kind: &str,
    account_id: i64,
    from_account_id: Option<i64>,
    item_index: i16,
    detail: serde_json::Value,
) -> Result<()> {
    let Some(s) = serial.filter(|&v| v > 0) else {
        return Ok(());
    };
    sqlx::query!(
        "INSERT INTO item_events (serial, kind, account_id, from_account_id, item_index, detail)
         VALUES ($1, $2, $3, $4, $5, $6)",
        s,
        kind,
        Some(account_id),
        from_account_id,
        Some(item_index),
        detail
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn credit_wallet_tx(tx: &mut Transaction<'_, Postgres>, account_id: i64, delta: i64) -> Result<i64> {
    if delta < 0 {
        return Err(StoreError::Invalid("crédito negativo no cofre".into()));
    }
    let bal = sqlx::query_scalar!(
        "INSERT INTO market_wallets (account_id, balance, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (account_id) DO UPDATE
           SET balance = market_wallets.balance + EXCLUDED.balance, updated_at = now()
         RETURNING balance",
        account_id,
        delta
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(bal)
}

async fn debit_wallet_tx(tx: &mut Transaction<'_, Postgres>, account_id: i64, amount: i64) -> Result<Option<i64>> {
    if amount <= 0 {
        return Ok(Some(wallet_balance_tx(tx, account_id).await?));
    }
    let bal = sqlx::query_scalar!(
        "UPDATE market_wallets
         SET balance = balance - $2, updated_at = now()
         WHERE account_id = $1 AND balance >= $2
         RETURNING balance",
        account_id,
        amount
    )
    .fetch_optional(&mut **tx)
    .await?;
    Ok(bal)
}

async fn wallet_balance_tx(tx: &mut Transaction<'_, Postgres>, account_id: i64) -> Result<i64> {
    Ok(
        sqlx::query_scalar!("SELECT balance FROM market_wallets WHERE account_id = $1", account_id)
            .fetch_optional(&mut **tx)
            .await?
            .unwrap_or(0),
    )
}

// ---------------------------------------------------------------- Cofre (> 2G)

pub async fn wallet_balance(pool: &PgPool, account_id: i64) -> Result<i64> {
    Ok(
        sqlx::query_scalar!("SELECT balance FROM market_wallets WHERE account_id = $1", account_id)
            .fetch_optional(pool)
            .await?
            .unwrap_or(0),
    )
}

pub async fn wallet_deposit(pool: &PgPool, account_id: i64, amount: i64) -> Result<i64> {
    if amount <= 0 {
        return Err(StoreError::Invalid("valor de depósito inválido".into()));
    }
    let mut tx = pool.begin().await?;
    let bal = credit_wallet_tx(&mut tx, account_id, amount).await?;
    tx.commit().await?;
    Ok(bal)
}

pub async fn wallet_withdraw(pool: &PgPool, account_id: i64, amount: i64) -> Result<Option<i64>> {
    if amount <= 0 {
        return Err(StoreError::Invalid("valor de saque inválido".into()));
    }
    let mut tx = pool.begin().await?;
    let Some(bal) = debit_wallet_tx(&mut tx, account_id, amount).await? else {
        return Ok(None);
    };
    tx.commit().await?;
    Ok(Some(bal))
}

// ---------------------------------------------------------------- Anúncios (Sell Listings)

#[derive(Debug, Clone)]
pub struct CreateListingInput {
    pub seller_account_id: i64,
    pub seller_name: String,
    pub item_serial: Option<i64>,
    pub item_index: i16,
    pub effects: [i16; 6],
    pub category: i16,
    pub grade: i16,
    pub is_stackable: bool,
    pub quantity: i32,
    pub unit_price: i64,
    pub duration_hours: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateListingOutcome {
    Created { listing_id: i64 },
    InvalidParams,
    LimitReached { max: i64 },
}

pub async fn create_listing(pool: &PgPool, inp: CreateListingInput) -> Result<CreateListingOutcome> {
    if inp.item_index <= 0
        || inp.unit_price <= 0
        || inp.unit_price > MAX_UNIT_PRICE
        || inp.quantity <= 0
        || inp.quantity > MAX_STACK_QUANTITY
        || (!inp.is_stackable && inp.quantity != 1)
    {
        return Ok(CreateListingOutcome::InvalidParams);
    }
    let hours = match inp.duration_hours {
        24 | 48 | 168 => inp.duration_hours,
        _ => 48,
    };
    let stats = extract_item_stats([
        (inp.effects[0], inp.effects[1]),
        (inp.effects[2], inp.effects[3]),
        (inp.effects[4], inp.effects[5]),
    ]);
    let is_stackable = inp.is_stackable || stats.has_amount_effect;
    let ef = with_stack_quantity(inp.effects, inp.quantity, is_stackable);

    let mut tx = pool.begin().await?;
    // Serializa criação simultânea de anúncios pela mesma conta.
    let _ = sqlx::query_scalar!("SELECT id FROM accounts WHERE id = $1 FOR UPDATE", inp.seller_account_id)
        .fetch_optional(&mut *tx)
        .await?;
    let active = sqlx::query_scalar!(
        "SELECT count(*) FROM market_listings WHERE seller_account_id = $1 AND status = 'active'",
        inp.seller_account_id
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(0);
    if active >= MAX_ACTIVE_LISTINGS_PER_ACCOUNT {
        return Ok(CreateListingOutcome::LimitReached {
            max: MAX_ACTIVE_LISTINGS_PER_ACCOUNT,
        });
    }

    let listing_id = sqlx::query_scalar!(
        "INSERT INTO market_listings (
            seller_account_id, seller_name, item_serial, item_index,
            ef1, ev1, ef2, ev2, ef3, ev3,
            category, grade, sanc, stat_damage, stat_magic, stat_crit, stat_ac, stat_hp, stat_mp,
            is_stackable, quantity, quantity_left, unit_price, expires_at
         ) VALUES (
            $1, $2, $3, $4,
            $5, $6, $7, $8, $9, $10,
            $11, $12, $13, $14, $15, $16, $17, $18, $19,
            $20, $21, $21, $22, now() + make_interval(hours => $23)
         ) RETURNING id",
        inp.seller_account_id,
        inp.seller_name,
        inp.item_serial,
        inp.item_index,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        inp.category,
        inp.grade,
        stats.sanc,
        stats.damage,
        stats.magic,
        stats.crit,
        stats.ac,
        stats.hp,
        stats.mp,
        is_stackable,
        inp.quantity,
        inp.unit_price,
        hours
    )
    .fetch_one(&mut *tx)
    .await?;

    log_market_item_event(
        &mut tx,
        inp.item_serial,
        "market_list",
        inp.seller_account_id,
        None,
        inp.item_index,
        serde_json::json!({
            "listing_id": listing_id,
            "quantity": inp.quantity,
            "unit_price": inp.unit_price
        }),
    )
    .await?;

    tx.commit().await?;
    Ok(CreateListingOutcome::Created { listing_id })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelListingOutcome {
    Cancelled { delivery_id: i64 },
    NotFoundOrInactive,
}

pub async fn cancel_listing(pool: &PgPool, account_id: i64, listing_id: i64) -> Result<CancelListingOutcome> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "SELECT id, item_serial, item_index, ef1, ev1, ef2, ev2, ef3, ev3, is_stackable, quantity_left
         FROM market_listings
         WHERE id = $1 AND seller_account_id = $2 AND status = 'active'
         FOR UPDATE",
        listing_id,
        account_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(CancelListingOutcome::NotFoundOrInactive);
    };

    sqlx::query!(
        "UPDATE market_listings SET status = 'cancelled', quantity_left = 0, updated_at = now() WHERE id = $1",
        row.id
    )
    .execute(&mut *tx)
    .await?;

    let ef = with_stack_quantity(
        [row.ef1, row.ev1, row.ef2, row.ev2, row.ef3, row.ev3],
        row.quantity_left,
        row.is_stackable,
    );
    let delivery_id = sqlx::query_scalar!(
        "INSERT INTO market_deliveries (
            account_id, source_kind, source_id, item_serial, item_index,
            ef1, ev1, ef2, ev2, ef3, ev3, quantity
         ) VALUES ($1, 'cancel', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
        account_id,
        row.id,
        row.item_serial,
        row.item_index,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        row.quantity_left
    )
    .fetch_one(&mut *tx)
    .await?;

    log_market_item_event(
        &mut tx,
        row.item_serial,
        "market_cancel",
        account_id,
        None,
        row.item_index,
        serde_json::json!({ "listing_id": row.id, "delivery_id": delivery_id }),
    )
    .await?;

    tx.commit().await?;
    Ok(CancelListingOutcome::Cancelled { delivery_id })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuyListingOutcome {
    Bought {
        listing_id: i64,
        seller_account_id: i64,
        seller_name: String,
        item_index: i16,
        sanc: i16,
        quantity: i32,
        total_price: i64,
        tax_paid: i64,
        seller_net: i64,
        delivery_id: i64,
        buyer_wallet_balance: i64,
    },
    NotFoundOrSold,
    CannotBuyOwn,
    InvalidQuantity,
    InsufficientFunds {
        required: i64,
        available: i64,
    },
}

/// Compra atômica (`SELECT ... FOR UPDATE`) de um anúncio ativo.
/// `extra_deposit` é o Gold trazido do inventário do comprador nesta operação (0 se pago 100% pelo Cofre).
pub async fn buy_listing(
    pool: &PgPool,
    buyer_account_id: i64,
    listing_id: i64,
    qty: i32,
    extra_deposit: i64,
    tax_pct: i64,
) -> Result<BuyListingOutcome> {
    if qty <= 0 || extra_deposit < 0 {
        return Ok(BuyListingOutcome::InvalidQuantity);
    }

    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "SELECT id, seller_account_id, seller_name, item_serial, item_index,
                ef1, ev1, ef2, ev2, ef3, ev3, sanc, is_stackable, quantity_left, unit_price
         FROM market_listings
         WHERE id = $1 AND status = 'active' AND expires_at > now()
         FOR UPDATE",
        listing_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(BuyListingOutcome::NotFoundOrSold);
    };

    if row.seller_account_id == buyer_account_id {
        return Ok(BuyListingOutcome::CannotBuyOwn);
    }
    if qty > row.quantity_left || (!row.is_stackable && qty != row.quantity_left) {
        return Ok(BuyListingOutcome::InvalidQuantity);
    }
    let Some(total_price) = row.unit_price.checked_mul(i64::from(qty)) else {
        return Ok(BuyListingOutcome::InvalidQuantity);
    };

    if extra_deposit > 0 {
        credit_wallet_tx(&mut tx, buyer_account_id, extra_deposit).await?;
    }
    let Some(buyer_wallet_balance) = debit_wallet_tx(&mut tx, buyer_account_id, total_price).await? else {
        let available = wallet_balance_tx(&mut tx, buyer_account_id).await?;
        // Rollback implícito desfaz `extra_deposit`.
        return Ok(BuyListingOutcome::InsufficientFunds {
            required: total_price,
            available,
        });
    };

    let tax_paid = sales_tax(total_price, tax_pct);
    let seller_net = total_price - tax_paid;
    credit_wallet_tx(&mut tx, row.seller_account_id, seller_net).await?;

    let remaining = row.quantity_left - qty;
    let next_status = if remaining == 0 { "sold" } else { "active" };
    sqlx::query!(
        "UPDATE market_listings SET quantity_left = $2, status = $3, updated_at = now() WHERE id = $1",
        row.id,
        remaining,
        next_status
    )
    .execute(&mut *tx)
    .await?;

    let ef = with_stack_quantity(
        [row.ef1, row.ev1, row.ef2, row.ev2, row.ef3, row.ev3],
        qty,
        row.is_stackable,
    );
    let delivery_serial = if remaining == 0 { row.item_serial } else { None };
    let delivery_id = sqlx::query_scalar!(
        "INSERT INTO market_deliveries (
            account_id, source_kind, source_id, item_serial, item_index,
            ef1, ev1, ef2, ev2, ef3, ev3, quantity
         ) VALUES ($1, 'purchase', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
        buyer_account_id,
        row.id,
        delivery_serial,
        row.item_index,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        qty
    )
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query!(
        "INSERT INTO market_sales_history (
            item_index, sanc, ef1, ev1, ef2, ev2, ef3, ev3,
            quantity, unit_price, total_price, tax_paid,
            seller_account_id, buyer_account_id, kind
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, 'listing')",
        row.item_index,
        row.sanc,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        qty,
        row.unit_price,
        total_price,
        tax_paid,
        row.seller_account_id,
        buyer_account_id
    )
    .execute(&mut *tx)
    .await?;

    log_market_item_event(
        &mut tx,
        delivery_serial,
        "market_buy",
        buyer_account_id,
        Some(row.seller_account_id),
        row.item_index,
        serde_json::json!({
            "listing_id": row.id,
            "quantity": qty,
            "total_price": total_price,
            "tax_paid": tax_paid
        }),
    )
    .await?;

    tx.commit().await?;
    Ok(BuyListingOutcome::Bought {
        listing_id: row.id,
        seller_account_id: row.seller_account_id,
        seller_name: row.seller_name,
        item_index: row.item_index,
        sanc: row.sanc,
        quantity: qty,
        total_price,
        tax_paid,
        seller_net,
        delivery_id,
        buyer_wallet_balance,
    })
}

// ---------------------------------------------------------------- Ordens de Compra (Buy Orders)

#[derive(Debug, Clone)]
pub struct CreateBuyOrderInput {
    pub buyer_account_id: i64,
    pub buyer_name: String,
    pub item_index: i16,
    pub category: i16,
    pub quantity: i32,
    pub unit_price: i64,
    pub duration_hours: i32,
    pub extra_deposit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateBuyOrderOutcome {
    Created {
        order_id: i64,
        escrow_total: i64,
        wallet_balance: i64,
    },
    InvalidParams,
    LimitReached {
        max: i64,
    },
    InsufficientFunds {
        required: i64,
        available: i64,
    },
}

pub async fn create_buy_order(pool: &PgPool, inp: CreateBuyOrderInput) -> Result<CreateBuyOrderOutcome> {
    if inp.item_index <= 0
        || inp.quantity <= 0
        || inp.quantity > MAX_BUY_ORDER_QUANTITY
        || inp.unit_price <= 0
        || inp.unit_price > MAX_UNIT_PRICE
        || inp.extra_deposit < 0
    {
        return Ok(CreateBuyOrderOutcome::InvalidParams);
    }
    let Some(escrow_total) = inp.unit_price.checked_mul(i64::from(inp.quantity)) else {
        return Ok(CreateBuyOrderOutcome::InvalidParams);
    };
    let hours = match inp.duration_hours {
        24 | 48 | 168 => inp.duration_hours,
        _ => 168,
    };

    let mut tx = pool.begin().await?;
    let _ = sqlx::query_scalar!("SELECT id FROM accounts WHERE id = $1 FOR UPDATE", inp.buyer_account_id)
        .fetch_optional(&mut *tx)
        .await?;
    let active = sqlx::query_scalar!(
        "SELECT count(*) FROM market_buy_orders WHERE buyer_account_id = $1 AND status = 'active'",
        inp.buyer_account_id
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(0);
    if active >= MAX_ACTIVE_BUY_ORDERS_PER_ACCOUNT {
        return Ok(CreateBuyOrderOutcome::LimitReached {
            max: MAX_ACTIVE_BUY_ORDERS_PER_ACCOUNT,
        });
    }

    if inp.extra_deposit > 0 {
        credit_wallet_tx(&mut tx, inp.buyer_account_id, inp.extra_deposit).await?;
    }
    let Some(wallet_balance) = debit_wallet_tx(&mut tx, inp.buyer_account_id, escrow_total).await? else {
        let available = wallet_balance_tx(&mut tx, inp.buyer_account_id).await?;
        return Ok(CreateBuyOrderOutcome::InsufficientFunds {
            required: escrow_total,
            available,
        });
    };

    let order_id = sqlx::query_scalar!(
        "INSERT INTO market_buy_orders (
            buyer_account_id, buyer_name, item_index, category,
            quantity, unit_price, escrow_remaining, expires_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(hours => $8))
         RETURNING id",
        inp.buyer_account_id,
        inp.buyer_name,
        inp.item_index,
        inp.category,
        inp.quantity,
        inp.unit_price,
        escrow_total,
        hours
    )
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(CreateBuyOrderOutcome::Created {
        order_id,
        escrow_total,
        wallet_balance,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelBuyOrderOutcome {
    Cancelled { refunded: i64, wallet_balance: i64 },
    NotFoundOrInactive,
}

pub async fn cancel_buy_order(pool: &PgPool, buyer_account_id: i64, order_id: i64) -> Result<CancelBuyOrderOutcome> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "SELECT id, escrow_remaining
         FROM market_buy_orders
         WHERE id = $1 AND buyer_account_id = $2 AND status = 'active'
         FOR UPDATE",
        order_id,
        buyer_account_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(CancelBuyOrderOutcome::NotFoundOrInactive);
    };

    sqlx::query!(
        "UPDATE market_buy_orders SET status = 'cancelled', escrow_remaining = 0, updated_at = now() WHERE id = $1",
        row.id
    )
    .execute(&mut *tx)
    .await?;

    let wallet_balance = credit_wallet_tx(&mut tx, buyer_account_id, row.escrow_remaining).await?;
    tx.commit().await?;
    Ok(CancelBuyOrderOutcome::Cancelled {
        refunded: row.escrow_remaining,
        wallet_balance,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillBuyOrderOutcome {
    Filled {
        order_id: i64,
        buyer_account_id: i64,
        buyer_name: String,
        item_index: i16,
        quantity: i32,
        total_price: i64,
        tax_paid: i64,
        seller_net: i64,
        delivery_id: i64,
        seller_wallet_balance: i64,
    },
    NotFoundOrFilled,
    CannotFillOwn,
    ItemMismatch,
    InvalidQuantity,
}

/// Vende itens empilháveis diretamente para uma Ordem de Compra ativa (`Vender Agora`).
#[allow(clippy::too_many_arguments)]
pub async fn fill_buy_order(
    pool: &PgPool,
    seller_account_id: i64,
    order_id: i64,
    item_serial: Option<i64>,
    item_index: i16,
    effects: [i16; 6],
    qty: i32,
    tax_pct: i64,
) -> Result<FillBuyOrderOutcome> {
    if qty <= 0 || qty > MAX_STACK_QUANTITY {
        return Ok(FillBuyOrderOutcome::InvalidQuantity);
    }

    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "SELECT id, buyer_account_id, buyer_name, item_index, quantity, quantity_filled, unit_price, escrow_remaining
         FROM market_buy_orders
         WHERE id = $1 AND status = 'active' AND expires_at > now()
         FOR UPDATE",
        order_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(FillBuyOrderOutcome::NotFoundOrFilled);
    };

    if row.buyer_account_id == seller_account_id {
        return Ok(FillBuyOrderOutcome::CannotFillOwn);
    }
    if row.item_index != item_index {
        return Ok(FillBuyOrderOutcome::ItemMismatch);
    }
    let remaining = row.quantity - row.quantity_filled;
    if qty > remaining {
        return Ok(FillBuyOrderOutcome::InvalidQuantity);
    }
    let Some(total_price) = row.unit_price.checked_mul(i64::from(qty)) else {
        return Ok(FillBuyOrderOutcome::InvalidQuantity);
    };
    if total_price > row.escrow_remaining {
        return Ok(FillBuyOrderOutcome::InvalidQuantity);
    }

    let tax_paid = sales_tax(total_price, tax_pct);
    let seller_net = total_price - tax_paid;
    let seller_wallet_balance = credit_wallet_tx(&mut tx, seller_account_id, seller_net).await?;

    let new_filled = row.quantity_filled + qty;
    let new_escrow = row.escrow_remaining - total_price;
    let next_status = if new_filled >= row.quantity { "filled" } else { "active" };
    sqlx::query!(
        "UPDATE market_buy_orders
         SET quantity_filled = $2, escrow_remaining = $3, status = $4, updated_at = now()
         WHERE id = $1",
        row.id,
        new_filled,
        new_escrow,
        next_status
    )
    .execute(&mut *tx)
    .await?;

    let ef = with_stack_quantity(effects, qty, true);
    let delivery_id = sqlx::query_scalar!(
        "INSERT INTO market_deliveries (
            account_id, source_kind, source_id, item_serial, item_index,
            ef1, ev1, ef2, ev2, ef3, ev3, quantity
         ) VALUES ($1, 'buy_order', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
        row.buyer_account_id,
        row.id,
        item_serial,
        row.item_index,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        qty
    )
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query!(
        "INSERT INTO market_sales_history (
            item_index, sanc, ef1, ev1, ef2, ev2, ef3, ev3,
            quantity, unit_price, total_price, tax_paid,
            seller_account_id, buyer_account_id, kind
         ) VALUES ($1, 0, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 'buy_order')",
        row.item_index,
        ef[0],
        ef[1],
        ef[2],
        ef[3],
        ef[4],
        ef[5],
        qty,
        row.unit_price,
        total_price,
        tax_paid,
        seller_account_id,
        row.buyer_account_id
    )
    .execute(&mut *tx)
    .await?;

    log_market_item_event(
        &mut tx,
        item_serial,
        "market_buy",
        row.buyer_account_id,
        Some(seller_account_id),
        row.item_index,
        serde_json::json!({
            "buy_order_id": row.id,
            "quantity": qty,
            "total_price": total_price,
            "tax_paid": tax_paid
        }),
    )
    .await?;

    tx.commit().await?;
    Ok(FillBuyOrderOutcome::Filled {
        order_id: row.id,
        buyer_account_id: row.buyer_account_id,
        buyer_name: row.buyer_name,
        item_index: row.item_index,
        quantity: qty,
        total_price,
        tax_paid,
        seller_net,
        delivery_id,
        seller_wallet_balance,
    })
}

// ---------------------------------------------------------------- Entregas (Claim) e Expiração

#[derive(Debug, Clone)]
pub struct ClaimedDelivery {
    pub id: i64,
    pub item_serial: Option<i64>,
    pub item_index: i16,
    pub effects: [i16; 6],
    pub quantity: i32,
}

pub async fn claim_delivery(pool: &PgPool, account_id: i64, delivery_id: i64) -> Result<Option<ClaimedDelivery>> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "UPDATE market_deliveries
         SET claimed_at = now()
         WHERE id = $1 AND account_id = $2 AND claimed_at IS NULL
         RETURNING id, item_serial, item_index, ef1, ev1, ef2, ev2, ef3, ev3, quantity",
        delivery_id,
        account_id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };

    log_market_item_event(
        &mut tx,
        row.item_serial,
        "market_claim",
        account_id,
        None,
        row.item_index,
        serde_json::json!({ "delivery_id": row.id, "quantity": row.quantity }),
    )
    .await?;

    tx.commit().await?;
    Ok(Some(ClaimedDelivery {
        id: row.id,
        item_serial: row.item_serial,
        item_index: row.item_index,
        effects: [row.ef1, row.ev1, row.ef2, row.ev2, row.ef3, row.ev3],
        quantity: row.quantity,
    }))
}

pub async fn unclaim_delivery(pool: &PgPool, account_id: i64, delivery_id: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE market_deliveries SET claimed_at = NULL WHERE id = $1 AND account_id = $2",
        delivery_id,
        account_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Devolve um item diretamente para `market_deliveries` caso o jogador desconecte durante
/// rollback de uma operação de mercado em andamento no `TMSrv`.
pub async fn insert_refund_delivery(
    pool: &PgPool,
    account_id: i64,
    item_index: i16,
    effects: [i16; 6],
    quantity: i32,
) -> Result<i64> {
    let id = sqlx::query_scalar!(
        "INSERT INTO market_deliveries (
            account_id, source_kind, source_id, item_serial, item_index,
            ef1, ev1, ef2, ev2, ef3, ev3, quantity
         ) VALUES ($1, 'cancel', NULL, NULL, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id",
        account_id,
        item_index,
        effects[0],
        effects[1],
        effects[2],
        effects[3],
        effects[4],
        effects[5],
        quantity.clamp(1, MAX_STACK_QUANTITY)
    )
    .fetch_one(pool)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExpireReport {
    pub expired_listings: u64,
    pub expired_buy_orders: u64,
}

/// Expira anúncios vencidos (devolvendo para `market_deliveries`) e ordens de compra vencidas
/// (estornando o saldo em custódia para `market_wallets`).
pub async fn expire_stale(pool: &PgPool) -> Result<ExpireReport> {
    let mut report = ExpireReport::default();

    let mut tx = pool.begin().await?;
    let expired_l = sqlx::query!(
        "SELECT id, seller_account_id, item_serial, item_index,
                ef1, ev1, ef2, ev2, ef3, ev3, is_stackable, quantity_left
         FROM market_listings
         WHERE status = 'active' AND expires_at <= now()
         FOR UPDATE SKIP LOCKED"
    )
    .fetch_all(&mut *tx)
    .await?;

    for row in expired_l {
        sqlx::query!(
            "UPDATE market_listings SET status = 'expired', quantity_left = 0, updated_at = now() WHERE id = $1",
            row.id
        )
        .execute(&mut *tx)
        .await?;
        if row.quantity_left > 0 {
            let ef = with_stack_quantity(
                [row.ef1, row.ev1, row.ef2, row.ev2, row.ef3, row.ev3],
                row.quantity_left,
                row.is_stackable,
            );
            sqlx::query!(
                "INSERT INTO market_deliveries (
                    account_id, source_kind, source_id, item_serial, item_index,
                    ef1, ev1, ef2, ev2, ef3, ev3, quantity
                 ) VALUES ($1, 'expired', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                row.seller_account_id,
                row.id,
                row.item_serial,
                row.item_index,
                ef[0],
                ef[1],
                ef[2],
                ef[3],
                ef[4],
                ef[5],
                row.quantity_left
            )
            .execute(&mut *tx)
            .await?;
        }
        report.expired_listings += 1;
    }

    let expired_b = sqlx::query!(
        "SELECT id, buyer_account_id, escrow_remaining
         FROM market_buy_orders
         WHERE status = 'active' AND expires_at <= now()
         FOR UPDATE SKIP LOCKED"
    )
    .fetch_all(&mut *tx)
    .await?;

    for row in expired_b {
        sqlx::query!(
            "UPDATE market_buy_orders SET status = 'expired', escrow_remaining = 0, updated_at = now() WHERE id = $1",
            row.id
        )
        .execute(&mut *tx)
        .await?;
        if row.escrow_remaining > 0 {
            credit_wallet_tx(&mut tx, row.buyer_account_id, row.escrow_remaining).await?;
        }
        report.expired_buy_orders += 1;
    }

    tx.commit().await?;
    Ok(report)
}

// ---------------------------------------------------------------- Consultas (In-game + Web)

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarketSort {
    #[default]
    PriceAsc = 0,
    PriceDesc = 1,
    SancDesc = 2,
    Newest = 3,
}

impl MarketSort {
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::PriceDesc,
            2 => Self::SancDesc,
            3 => Self::Newest,
            _ => Self::PriceAsc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatFilterKind {
    #[default]
    None = 0,
    Damage = 1,
    Magic = 2,
    Crit = 3,
    Ac = 4,
    Hp = 5,
    Mp = 6,
}

impl StatFilterKind {
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Damage,
            2 => Self::Magic,
            3 => Self::Crit,
            4 => Self::Ac,
            5 => Self::Hp,
            6 => Self::Mp,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BrowseFilter {
    /// Lista opcional de `item_index` filtrados por busca textual de nome.
    pub item_indices: Option<Vec<i16>>,
    pub category: Option<i16>,
    pub grade: Option<i16>,
    pub min_sanc: Option<i16>,
    pub max_price: Option<i64>,
    pub stat_kind: StatFilterKind,
    pub stat_min: i32,
    pub sort: MarketSort,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone)]
pub struct ListingRow {
    pub id: i64,
    pub seller_account_id: i64,
    pub seller_name: String,
    pub item_index: i16,
    pub effects: [i16; 6],
    pub category: i16,
    pub grade: i16,
    pub sanc: i16,
    pub is_stackable: bool,
    pub quantity_left: i32,
    pub unit_price: i64,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BrowsePage {
    pub total: i64,
    pub rows: Vec<ListingRow>,
}

pub async fn browse_listings(pool: &PgPool, f: &BrowseFilter) -> Result<BrowsePage> {
    let page_size = f.page_size.clamp(1, 50);
    let offset = f.page.max(0) * page_size;
    let use_items = f.item_indices.is_some();
    let item_ids: Vec<i16> = f.item_indices.clone().unwrap_or_default();
    if use_items && item_ids.is_empty() {
        return Ok(BrowsePage {
            total: 0,
            rows: Vec::new(),
        });
    }
    let min_dmg = (f.stat_kind == StatFilterKind::Damage).then_some(f.stat_min);
    let min_mag = (f.stat_kind == StatFilterKind::Magic).then_some(f.stat_min);
    let min_crit = (f.stat_kind == StatFilterKind::Crit).then_some(f.stat_min);
    let min_ac = (f.stat_kind == StatFilterKind::Ac).then_some(f.stat_min);
    let min_hp = (f.stat_kind == StatFilterKind::Hp).then_some(f.stat_min);
    let min_mp = (f.stat_kind == StatFilterKind::Mp).then_some(f.stat_min);
    let sort_code: i32 = match f.sort {
        MarketSort::PriceAsc => 0,
        MarketSort::PriceDesc => 1,
        MarketSort::SancDesc => 2,
        MarketSort::Newest => 3,
    };

    let total = sqlx::query_scalar!(
        "SELECT count(*)
         FROM market_listings
         WHERE status = 'active' AND expires_at > now()
           AND (NOT $1 OR item_index = ANY($2))
           AND ($3::smallint IS NULL OR category = $3)
           AND ($4::smallint IS NULL OR grade = $4)
           AND ($5::smallint IS NULL OR sanc >= $5)
           AND ($6::bigint IS NULL OR unit_price <= $6)
           AND ($7::int IS NULL OR stat_damage >= $7)
           AND ($8::int IS NULL OR stat_magic >= $8)
           AND ($9::int IS NULL OR stat_crit >= $9)
           AND ($10::int IS NULL OR stat_ac >= $10)
           AND ($11::int IS NULL OR stat_hp >= $11)
           AND ($12::int IS NULL OR stat_mp >= $12)",
        use_items,
        &item_ids,
        f.category,
        f.grade,
        f.min_sanc,
        f.max_price,
        min_dmg,
        min_mag,
        min_crit,
        min_ac,
        min_hp,
        min_mp
    )
    .fetch_one(pool)
    .await?
    .unwrap_or(0);

    let rows = sqlx::query!(
        "SELECT id, seller_account_id, seller_name, item_index,
                ef1, ev1, ef2, ev2, ef3, ev3,
                category, grade, sanc, is_stackable, quantity_left, unit_price, expires_at
         FROM market_listings
         WHERE status = 'active' AND expires_at > now()
           AND (NOT $1 OR item_index = ANY($2))
           AND ($3::smallint IS NULL OR category = $3)
           AND ($4::smallint IS NULL OR grade = $4)
           AND ($5::smallint IS NULL OR sanc >= $5)
           AND ($6::bigint IS NULL OR unit_price <= $6)
           AND ($7::int IS NULL OR stat_damage >= $7)
           AND ($8::int IS NULL OR stat_magic >= $8)
           AND ($9::int IS NULL OR stat_crit >= $9)
           AND ($10::int IS NULL OR stat_ac >= $10)
           AND ($11::int IS NULL OR stat_hp >= $11)
           AND ($12::int IS NULL OR stat_mp >= $12)
         ORDER BY
           CASE WHEN $13 = 0 THEN unit_price END ASC,
           CASE WHEN $13 = 1 THEN unit_price END DESC,
           CASE WHEN $13 = 2 THEN sanc END DESC,
           CASE WHEN $13 = 3 THEN id END DESC,
           unit_price ASC, id DESC
         LIMIT $14 OFFSET $15",
        use_items,
        &item_ids,
        f.category,
        f.grade,
        f.min_sanc,
        f.max_price,
        min_dmg,
        min_mag,
        min_crit,
        min_ac,
        min_hp,
        min_mp,
        sort_code,
        page_size,
        offset
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| ListingRow {
        id: r.id,
        seller_account_id: r.seller_account_id,
        seller_name: r.seller_name,
        item_index: r.item_index,
        effects: [r.ef1, r.ev1, r.ef2, r.ev2, r.ef3, r.ev3],
        category: r.category,
        grade: r.grade,
        sanc: r.sanc,
        is_stackable: r.is_stackable,
        quantity_left: r.quantity_left,
        unit_price: r.unit_price,
        expires_at: r.expires_at,
    })
    .collect();

    Ok(BrowsePage { total, rows })
}

#[derive(Debug, Clone)]
pub struct BuyOrderRow {
    pub id: i64,
    pub buyer_account_id: i64,
    pub buyer_name: String,
    pub item_index: i16,
    pub category: i16,
    pub quantity: i32,
    pub quantity_filled: i32,
    pub unit_price: i64,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BuyOrdersPage {
    pub total: i64,
    pub rows: Vec<BuyOrderRow>,
}

pub async fn browse_buy_orders(
    pool: &PgPool,
    item_indices: Option<&[i16]>,
    category: Option<i16>,
    page: i64,
    page_size: i64,
) -> Result<BuyOrdersPage> {
    let page_size = page_size.clamp(1, 50);
    let offset = page.max(0) * page_size;
    let use_items = item_indices.is_some();
    let ids: Vec<i16> = item_indices.map(<[i16]>::to_vec).unwrap_or_default();
    if use_items && ids.is_empty() {
        return Ok(BuyOrdersPage {
            total: 0,
            rows: Vec::new(),
        });
    }

    let total = sqlx::query_scalar!(
        "SELECT count(*)
         FROM market_buy_orders
         WHERE status = 'active' AND expires_at > now()
           AND (NOT $1 OR item_index = ANY($2))
           AND ($3::smallint IS NULL OR category = $3)",
        use_items,
        &ids,
        category
    )
    .fetch_one(pool)
    .await?
    .unwrap_or(0);

    let rows = sqlx::query_as!(
        BuyOrderRow,
        "SELECT id, buyer_account_id, buyer_name, item_index, category,
                quantity, quantity_filled, unit_price, expires_at
         FROM market_buy_orders
         WHERE status = 'active' AND expires_at > now()
           AND (NOT $1 OR item_index = ANY($2))
           AND ($3::smallint IS NULL OR category = $3)
         ORDER BY unit_price DESC, id ASC
         LIMIT $4 OFFSET $5",
        use_items,
        &ids,
        category,
        page_size,
        offset
    )
    .fetch_all(pool)
    .await?;

    Ok(BuyOrdersPage { total, rows })
}

#[derive(Debug, Clone)]
pub struct SaleHistoryRow {
    pub item_index: i16,
    pub sanc: i16,
    pub quantity: i32,
    pub unit_price: i64,
    pub total_price: i64,
    pub kind: String,
    pub seller_account_id: i64,
    pub buyer_account_id: i64,
    pub sold_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct ItemPriceStats {
    pub item_index: i16,
    pub sanc_filter: Option<i16>,
    pub lowest_active_price: Option<i64>,
    pub active_listing_count: i64,
    pub highest_buy_order_price: Option<i64>,
    pub highest_buy_order_id: Option<i64>,
    pub highest_buy_order_remaining: i32,
    pub avg_price_7d: Option<i64>,
    pub avg_price_30d: Option<i64>,
    pub volume_7d: i64,
    pub recent_sales: Vec<SaleHistoryRow>,
}

/// Estatísticas ao vivo + histórico recente para o painel "Vender" e para `/mercado/item/{id}`.
pub async fn item_price_stats(pool: &PgPool, item_index: i16, sanc: Option<i16>) -> Result<ItemPriceStats> {
    let listing_agg = sqlx::query!(
        r#"SELECT min(unit_price) AS "min_price?", count(*) AS "cnt!"
           FROM market_listings
           WHERE status = 'active' AND expires_at > now()
             AND item_index = $1
             AND ($2::smallint IS NULL OR sanc = $2)"#,
        item_index,
        sanc
    )
    .fetch_one(pool)
    .await?;

    let top_buy = sqlx::query!(
        "SELECT id, unit_price, (quantity - quantity_filled) AS remaining
         FROM market_buy_orders
         WHERE status = 'active' AND expires_at > now() AND item_index = $1
         ORDER BY unit_price DESC, id ASC
         LIMIT 1",
        item_index
    )
    .fetch_optional(pool)
    .await?;

    let hist_7d = sqlx::query!(
        r#"SELECT CAST(round(avg(unit_price)) AS bigint) AS "avg_price?",
                  COALESCE(sum(quantity), 0)::bigint AS "vol!"
           FROM market_sales_history
           WHERE item_index = $1
             AND ($2::smallint IS NULL OR sanc = $2)
             AND sold_at >= now() - interval '7 days'"#,
        item_index,
        sanc
    )
    .fetch_one(pool)
    .await?;

    let avg_30d = sqlx::query_scalar!(
        r#"SELECT CAST(round(avg(unit_price)) AS bigint) AS "avg_price?"
           FROM market_sales_history
           WHERE item_index = $1
             AND ($2::smallint IS NULL OR sanc = $2)
             AND sold_at >= now() - interval '30 days'"#,
        item_index,
        sanc
    )
    .fetch_one(pool)
    .await?;

    let recent_sales = sqlx::query_as!(
        SaleHistoryRow,
        "SELECT item_index, sanc, quantity, unit_price, total_price, kind, seller_account_id, buyer_account_id, sold_at
         FROM market_sales_history
         WHERE item_index = $1 AND ($2::smallint IS NULL OR sanc = $2)
         ORDER BY sold_at DESC
         LIMIT 20",
        item_index,
        sanc
    )
    .fetch_all(pool)
    .await?;

    Ok(ItemPriceStats {
        item_index,
        sanc_filter: sanc,
        lowest_active_price: listing_agg.min_price,
        active_listing_count: listing_agg.cnt,
        highest_buy_order_price: top_buy.as_ref().map(|r| r.unit_price),
        highest_buy_order_id: top_buy.as_ref().map(|r| r.id),
        highest_buy_order_remaining: top_buy.and_then(|r| r.remaining).unwrap_or(0),
        avg_price_7d: hist_7d.avg_price,
        avg_price_30d: avg_30d,
        volume_7d: hist_7d.vol,
        recent_sales,
    })
}

#[derive(Debug, Clone)]
pub struct DeliveryRow {
    pub id: i64,
    pub source_kind: String,
    pub item_index: i16,
    pub effects: [i16; 6],
    pub quantity: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct AccountMarketDashboard {
    pub wallet_balance: i64,
    pub listings: Vec<ListingRow>,
    pub buy_orders: Vec<BuyOrderRow>,
    pub deliveries: Vec<DeliveryRow>,
    pub recent_history: Vec<SaleHistoryRow>,
}

pub async fn account_dashboard(pool: &PgPool, account_id: i64) -> Result<AccountMarketDashboard> {
    let wallet_balance = wallet_balance(pool, account_id).await?;

    let listings = sqlx::query!(
        "SELECT id, seller_account_id, seller_name, item_index,
                ef1, ev1, ef2, ev2, ef3, ev3,
                category, grade, sanc, is_stackable, quantity_left, unit_price, expires_at
         FROM market_listings
         WHERE seller_account_id = $1 AND status = 'active'
         ORDER BY created_at DESC",
        account_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| ListingRow {
        id: r.id,
        seller_account_id: r.seller_account_id,
        seller_name: r.seller_name,
        item_index: r.item_index,
        effects: [r.ef1, r.ev1, r.ef2, r.ev2, r.ef3, r.ev3],
        category: r.category,
        grade: r.grade,
        sanc: r.sanc,
        is_stackable: r.is_stackable,
        quantity_left: r.quantity_left,
        unit_price: r.unit_price,
        expires_at: r.expires_at,
    })
    .collect();

    let buy_orders = sqlx::query_as!(
        BuyOrderRow,
        "SELECT id, buyer_account_id, buyer_name, item_index, category,
                quantity, quantity_filled, unit_price, expires_at
         FROM market_buy_orders
         WHERE buyer_account_id = $1 AND status = 'active'
         ORDER BY created_at DESC",
        account_id
    )
    .fetch_all(pool)
    .await?;

    let deliveries = sqlx::query!(
        "SELECT id, source_kind, item_index, ef1, ev1, ef2, ev2, ef3, ev3, quantity, created_at
         FROM market_deliveries
         WHERE account_id = $1 AND claimed_at IS NULL
         ORDER BY created_at ASC
         LIMIT 50",
        account_id
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| DeliveryRow {
        id: r.id,
        source_kind: r.source_kind,
        item_index: r.item_index,
        effects: [r.ef1, r.ev1, r.ef2, r.ev2, r.ef3, r.ev3],
        quantity: r.quantity,
        created_at: r.created_at,
    })
    .collect();

    let recent_history = sqlx::query_as!(
        SaleHistoryRow,
        "SELECT item_index, sanc, quantity, unit_price, total_price, kind, seller_account_id, buyer_account_id, sold_at
         FROM market_sales_history
         WHERE seller_account_id = $1 OR buyer_account_id = $1
         ORDER BY sold_at DESC
         LIMIT 20",
        account_id
    )
    .fetch_all(pool)
    .await?;

    Ok(AccountMarketDashboard {
        wallet_balance,
        listings,
        buy_orders,
        deliveries,
        recent_history,
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AccountMarketSummary {
    pub wallet_balance: i64,
    pub active_listings: i64,
    pub active_buy_orders: i64,
    pub pending_deliveries: i64,
}

/// Resumo em lote para o portal `/conta` (evita N+1 queries).
pub async fn account_market_summary_batch(
    pool: &PgPool,
    account_ids: &[i64],
) -> Result<HashMap<i64, AccountMarketSummary>> {
    if account_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut out: HashMap<i64, AccountMarketSummary> = HashMap::new();
    for r in sqlx::query!(
        "SELECT account_id, balance FROM market_wallets WHERE account_id = ANY($1)",
        account_ids
    )
    .fetch_all(pool)
    .await?
    {
        out.entry(r.account_id).or_default().wallet_balance = r.balance;
    }
    for r in sqlx::query!(
        r#"SELECT seller_account_id AS account_id, count(*) AS "cnt!"
           FROM market_listings
           WHERE seller_account_id = ANY($1) AND status = 'active' AND expires_at > now()
           GROUP BY seller_account_id"#,
        account_ids
    )
    .fetch_all(pool)
    .await?
    {
        out.entry(r.account_id).or_default().active_listings = r.cnt;
    }
    for r in sqlx::query!(
        r#"SELECT buyer_account_id AS account_id, count(*) AS "cnt!"
           FROM market_buy_orders
           WHERE buyer_account_id = ANY($1) AND status = 'active' AND expires_at > now()
           GROUP BY buyer_account_id"#,
        account_ids
    )
    .fetch_all(pool)
    .await?
    {
        out.entry(r.account_id).or_default().active_buy_orders = r.cnt;
    }
    for r in sqlx::query!(
        r#"SELECT account_id, count(*) AS "cnt!"
           FROM market_deliveries
           WHERE account_id = ANY($1) AND claimed_at IS NULL
           GROUP BY account_id"#,
        account_ids
    )
    .fetch_all(pool)
    .await?
    {
        out.entry(r.account_id).or_default().pending_deliveries = r.cnt;
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MarketGlobalOverview {
    pub active_listings: i64,
    pub active_buy_orders: i64,
    pub sales_24h: i64,
    pub volume_gold_24h: i64,
}

pub async fn market_global_overview(pool: &PgPool) -> Result<MarketGlobalOverview> {
    let row = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM market_listings WHERE status = 'active' AND expires_at > now()) AS "listings!",
             (SELECT count(*) FROM market_buy_orders WHERE status = 'active' AND expires_at > now()) AS "orders!",
             (SELECT count(*) FROM market_sales_history WHERE sold_at >= now() - interval '24 hours') AS "sales!",
             (SELECT COALESCE(sum(total_price), 0)::bigint FROM market_sales_history WHERE sold_at >= now() - interval '24 hours') AS "vol!""#
    )
    .fetch_one(pool)
    .await?;
    Ok(MarketGlobalOverview {
        active_listings: row.listings,
        active_buy_orders: row.orders,
        sales_24h: row.sales,
        volume_gold_24h: row.vol,
    })
}

/// Busca `account_id` por nome normalizado (case-insensitive).
pub async fn account_id_by_name(pool: &PgPool, name: &[u8]) -> Result<Option<i64>> {
    crate::store::account_id(pool, name).await
}

/// Retorna `name` da conta (para notificar o vendedor online no TMSrv).
pub async fn account_name_by_id(pool: &PgPool, account_id: i64) -> Result<Option<String>> {
    Ok(sqlx::query_scalar!("SELECT name FROM accounts WHERE id = $1", account_id)
        .fetch_optional(pool)
        .await?)
}
