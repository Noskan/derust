//! Compact, bounds-checked, little-endian binary wire protocol for Mercado Global Offline.
//!
//! Shared between `DBSrv` and `TMSrv` (`tmsrv-core`), and mirrored on the C++/WASM client
//! (`client/src/ui/MarketHub.cpp`). Every packet fits well within [`super::MAX_MESSAGE_SIZE`]
//! (`8192` bytes).

use super::types::Item;
use super::{ACCOUNTNAME_LENGTH, FLAG_DB2GAME, FLAG_GAME2DB, HEADER_SIZE, MAX_MESSAGE_SIZE, NAME_LENGTH};

/// Client -> TMSrv market request opcode (`0x03F2`).
pub const MSG_MARKET_REQ_OPCODE: i16 = 0x03F2;
/// TMSrv -> Client market response / push notification opcode (`0x03F3`).
pub const MSG_MARKET_RESP_OPCODE: i16 = 0x03F3;

/// TMSrv -> DBSrv market request opcode (`242 | FLAG_GAME2DB = 0x08F2`).
pub const DB_MARKET_REQ_OPCODE: i16 = (242 | FLAG_GAME2DB) as i16;
/// DBSrv -> TMSrv market response opcode (`243 | FLAG_DB2GAME = 0x04F3`).
pub const DB_MARKET_RESP_OPCODE: i16 = (243 | FLAG_DB2GAME) as i16;
/// DBSrv -> TMSrv real-time sale/buy-order notification opcode (`244 | FLAG_DB2GAME = 0x04F4`).
pub const DB_MARKET_NOTIFY_OPCODE: i16 = (244 | FLAG_DB2GAME) as i16;

/// Maximum item IDs passed in a single client name-search filter packet.
pub const MAX_SEARCH_ITEMS: usize = 64;
/// Sentinel value in `item_count` meaning client text search matched zero items.
pub const SEARCH_EMPTY_SENTINEL: u8 = 0xFF;
/// Maximum listings/orders returned per browse page.
pub const MARKET_PAGE_SIZE: usize = 20;

/// Sub-operation identifiers shared across client, TMSrv, and DBSrv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MarketSubOp {
    BrowseListings = 1,
    BrowseBuyOrders = 2,
    ItemPriceStats = 3,
    MyDashboard = 4,
    CreateListing = 5,
    BuyListing = 6,
    CancelListing = 7,
    CreateBuyOrder = 8,
    FillBuyOrder = 9,
    CancelBuyOrder = 10,
    ClaimDelivery = 11,
    DepositGold = 12,
    WithdrawGold = 13,
    NotifyPush = 15,
    // Internal TMSrv -> DBSrv rollback/recovery sub-ops.
    UnclaimDelivery = 20,
    RefundToWallet = 21,
    RefundItemToDelivery = 22,
}

impl MarketSubOp {
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::BrowseListings),
            2 => Some(Self::BrowseBuyOrders),
            3 => Some(Self::ItemPriceStats),
            4 => Some(Self::MyDashboard),
            5 => Some(Self::CreateListing),
            6 => Some(Self::BuyListing),
            7 => Some(Self::CancelListing),
            8 => Some(Self::CreateBuyOrder),
            9 => Some(Self::FillBuyOrder),
            10 => Some(Self::CancelBuyOrder),
            11 => Some(Self::ClaimDelivery),
            12 => Some(Self::DepositGold),
            13 => Some(Self::WithdrawGold),
            15 => Some(Self::NotifyPush),
            20 => Some(Self::UnclaimDelivery),
            21 => Some(Self::RefundToWallet),
            22 => Some(Self::RefundItemToDelivery),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::BrowseListings | Self::BrowseBuyOrders | Self::ItemPriceStats)
    }
}

/// Wire status codes returned to the client and TMSrv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MarketStatus {
    Ok = 0,
    NotFound = 1,
    InsufficientFunds = 2,
    LimitReached = 3,
    InvalidParams = 4,
    CannotSelf = 5,
    ItemMismatch = 6,
    InventoryFull = 7,
    NotInCity = 8,
    Busy = 9,
    DbError = 10,
    CoinCap = 11,
    NotTradeable = 12,
}

impl MarketStatus {
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Ok,
            1 => Self::NotFound,
            2 => Self::InsufficientFunds,
            3 => Self::LimitReached,
            4 => Self::InvalidParams,
            5 => Self::CannotSelf,
            6 => Self::ItemMismatch,
            7 => Self::InventoryFull,
            8 => Self::NotInCity,
            9 => Self::Busy,
            11 => Self::CoinCap,
            12 => Self::NotTradeable,
            _ => Self::DbError,
        }
    }
}

/// Client search item-index filter representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemFilterWire {
    /// No item index restriction.
    All,
    /// Client search matched zero items — result is empty.
    EmptyMatch,
    /// Explicit set of matching `item_index` values (`<= MAX_SEARCH_ITEMS`).
    Ids(Vec<i16>),
}

/// Decoded client `MSG_MarketReq` (`0x03F2`) packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientMarketReq {
    pub req_id: u32,
    pub body: ClientMarketBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMarketBody {
    BrowseListings {
        category: i8,
        grade: i8,
        min_sanc: i8,
        stat_kind: u8,
        stat_min: i32,
        max_price: i64,
        sort: u8,
        page: u16,
        items: ItemFilterWire,
    },
    BrowseBuyOrders {
        category: i8,
        page: u16,
        items: ItemFilterWire,
    },
    ItemPriceStats {
        item_index: i16,
        sanc_opt: i8,
    },
    MyDashboard,
    CreateListing {
        source: u8,
        slot: u8,
        quantity: u16,
        unit_price: i64,
        duration_hours: u16,
    },
    BuyListing {
        listing_id: i64,
        quantity: u16,
        extra_gold: i32,
    },
    CancelListing {
        listing_id: i64,
    },
    CreateBuyOrder {
        item_index: i16,
        quantity: u16,
        unit_price: i64,
        duration_hours: u16,
        extra_gold: i32,
    },
    FillBuyOrder {
        order_id: i64,
        source: u8,
        slot: u8,
        quantity: u16,
    },
    CancelBuyOrder {
        order_id: i64,
    },
    ClaimDelivery {
        delivery_id: i64,
    },
    DepositGold {
        source: u8,
        amount: i32,
    },
    WithdrawGold {
        dest: u8,
        amount: i32,
    },
}

/// Enriched `TMSrv -> DBSrv` (`DB_MARKET_REQ`, `0x08F2`) packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbMarketReq {
    pub conn: u16,
    pub req_id: u32,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub char_name: [u8; NAME_LENGTH],
    pub village: i8,
    pub tax_pct: u8,
    pub body: DbMarketBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbMarketBody {
    BrowseListings {
        category: i8,
        grade: i8,
        min_sanc: i8,
        stat_kind: u8,
        stat_min: i32,
        max_price: i64,
        sort: u8,
        page: u16,
        items: ItemFilterWire,
    },
    BrowseBuyOrders {
        category: i8,
        page: u16,
        items: ItemFilterWire,
    },
    ItemPriceStats {
        item_index: i16,
        sanc_opt: i8,
    },
    MyDashboard,
    CreateListing {
        item: Item,
        category: i16,
        grade: i16,
        is_stackable: bool,
        quantity: u16,
        unit_price: i64,
        duration_hours: u16,
        source: u8,
        slot: u8,
        fee_paid: i32,
    },
    BuyListing {
        listing_id: i64,
        quantity: u16,
        extra_deposit: i64,
    },
    CancelListing {
        listing_id: i64,
    },
    CreateBuyOrder {
        item_index: i16,
        category: i16,
        quantity: u16,
        unit_price: i64,
        duration_hours: u16,
        extra_deposit: i64,
    },
    FillBuyOrder {
        order_id: i64,
        item: Item,
        quantity: u16,
        source: u8,
        slot: u8,
    },
    CancelBuyOrder {
        order_id: i64,
    },
    ClaimDelivery {
        delivery_id: i64,
    },
    DepositGold {
        source: u8,
        amount: i64,
    },
    WithdrawGold {
        dest: u8,
        amount: i64,
    },
    UnclaimDelivery {
        delivery_id: i64,
    },
    RefundToWallet {
        amount: i64,
    },
    RefundItemToDelivery {
        item: Item,
        quantity: u16,
    },
}

impl DbMarketBody {
    #[must_use]
    pub const fn sub_op(&self) -> MarketSubOp {
        match self {
            Self::BrowseListings { .. } => MarketSubOp::BrowseListings,
            Self::BrowseBuyOrders { .. } => MarketSubOp::BrowseBuyOrders,
            Self::ItemPriceStats { .. } => MarketSubOp::ItemPriceStats,
            Self::MyDashboard => MarketSubOp::MyDashboard,
            Self::CreateListing { .. } => MarketSubOp::CreateListing,
            Self::BuyListing { .. } => MarketSubOp::BuyListing,
            Self::CancelListing { .. } => MarketSubOp::CancelListing,
            Self::CreateBuyOrder { .. } => MarketSubOp::CreateBuyOrder,
            Self::FillBuyOrder { .. } => MarketSubOp::FillBuyOrder,
            Self::CancelBuyOrder { .. } => MarketSubOp::CancelBuyOrder,
            Self::ClaimDelivery { .. } => MarketSubOp::ClaimDelivery,
            Self::DepositGold { .. } => MarketSubOp::DepositGold,
            Self::WithdrawGold { .. } => MarketSubOp::WithdrawGold,
            Self::UnclaimDelivery { .. } => MarketSubOp::UnclaimDelivery,
            Self::RefundToWallet { .. } => MarketSubOp::RefundToWallet,
            Self::RefundItemToDelivery { .. } => MarketSubOp::RefundItemToDelivery,
        }
    }
}

/// `DBSrv -> TMSrv` (`DB_MARKET_RESP`, `0x04F3`) packet containing TMSrv side-effect metadata
/// plus the pre-encoded client body (`client_body`) to forward inside `MSG_MarketResp` (`0x03F3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbMarketResp {
    pub conn: u16,
    pub req_id: u32,
    pub sub_op: MarketSubOp,
    pub status: MarketStatus,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub village: i8,
    pub tax_pct: u8,
    pub tax_paid: i64,
    pub wallet_balance: i64,
    pub aux_gold: i64,
    pub aux_source: u8,
    pub aux_slot: u8,
    pub aux_item: Item,
    pub aux_qty: u16,
    pub aux_delivery_id: i64,
    /// Pre-encoded body starting after the 16-byte client response prefix (`sub_op..wallet_balance`).
    pub client_body: Vec<u8>,
}

/// `DBSrv -> TMSrv` (`DB_MARKET_NOTIFY`, `0x04F4`) real-time counterparty notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbMarketNotify {
    pub conn: u16,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    /// `0` = listing sold, `1` = buy order filled.
    pub kind: u8,
    pub sanc: u8,
    pub item_index: i16,
    pub quantity: u16,
    pub amount_gold: i64,
    pub wallet_balance: i64,
}

// ---------------------------------------------------------------- Compact Wire Records

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingWire {
    pub id: i64,
    pub item: Item,
    pub sanc: u8,
    pub grade: u8,
    pub category: u8,
    pub is_stackable: bool,
    pub quantity_left: u16,
    pub unit_price: i64,
    pub expires_in_secs: u32,
    pub seller_name: [u8; NAME_LENGTH],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyOrderWire {
    pub id: i64,
    pub item_index: i16,
    pub category: u8,
    pub quantity: u16,
    pub quantity_filled: u16,
    pub unit_price: i64,
    pub expires_in_secs: u32,
    pub buyer_name: [u8; NAME_LENGTH],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryWire {
    pub id: i64,
    pub item: Item,
    pub quantity: u16,
    /// `0=purchase`, `1=buy_order`, `2=cancel`, `3=expired`.
    pub source_kind: u8,
    pub age_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleHistoryWire {
    pub item_index: i16,
    pub sanc: u8,
    /// bit 0 = `buy_order`, bit 1 = `is_seller`.
    pub flags: u8,
    pub quantity: u16,
    pub unit_price: i64,
    pub total_price: i64,
    pub age_secs: u32,
}

// ---------------------------------------------------------------- Reader / Writer Helpers

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8], start: usize) -> Option<Self> {
        if start > buf.len() {
            return None;
        }
        Some(Self { buf, pos: start })
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i8(&mut self) -> Option<i8> {
        Some(self.u8()? as i8)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn item(&mut self) -> Option<Item> {
        Some(Item::from_bits(self.u64()?))
    }
    fn fixed<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn item_filter(&mut self) -> Option<ItemFilterWire> {
        let count = self.u8()?;
        if count == 0 {
            return Some(ItemFilterWire::All);
        }
        if count == SEARCH_EMPTY_SENTINEL {
            return Some(ItemFilterWire::EmptyMatch);
        }
        let n = usize::from(count);
        if n > MAX_SEARCH_ITEMS {
            return None;
        }
        let mut ids = Vec::with_capacity(n);
        for _ in 0..n {
            ids.push(self.i16()?);
        }
        Some(ItemFilterWire::Ids(ids))
    }
}

fn put_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}
fn put_i8(out: &mut Vec<u8>, v: i8) {
    out.push(v as u8);
}
fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_item(out: &mut Vec<u8>, it: Item) {
    out.extend_from_slice(&it.to_bits().to_le_bytes());
}
fn put_item_filter(out: &mut Vec<u8>, f: &ItemFilterWire) {
    match f {
        ItemFilterWire::All => put_u8(out, 0),
        ItemFilterWire::EmptyMatch => put_u8(out, SEARCH_EMPTY_SENTINEL),
        ItemFilterWire::Ids(ids) => {
            let n = ids.len().min(MAX_SEARCH_ITEMS);
            put_u8(out, n as u8);
            for &id in &ids[..n] {
                put_i16(out, id);
            }
        }
    }
}

fn begin_packet(opcode: i16, id: u16, tick: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(&[0u8; HEADER_SIZE]);
    out[4..6].copy_from_slice(&opcode.to_le_bytes());
    out[6..8].copy_from_slice(&id.to_le_bytes());
    out[8..12].copy_from_slice(&tick.to_le_bytes());
    out
}

fn finish_packet(mut out: Vec<u8>) -> Option<Vec<u8>> {
    if out.len() < HEADER_SIZE || out.len() > MAX_MESSAGE_SIZE {
        return None;
    }
    let sz = out.len() as u16;
    out[0..2].copy_from_slice(&sz.to_le_bytes());
    Some(out)
}

/// Copies a UTF-8/ASCII string into a fixed NUL-padded wire name buffer.
#[must_use]
pub fn copy_fixed_name<const N: usize>(s: &str) -> [u8; N] {
    let mut out = [0u8; N];
    let bytes = s.as_bytes();
    let len = bytes.len().min(N.saturating_sub(1));
    out[..len].copy_from_slice(&bytes[..len]);
    out
}

// ---------------------------------------------------------------- Client Req Codec

impl ClientMarketReq {
    /// Decodes a client `MSG_MarketReq` (`0x03F2`) frame including its 12-byte WYD header.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        let mut r = Reader::new(raw, HEADER_SIZE)?;
        let sub_op = MarketSubOp::from_u8(r.u8()?)?;
        let req_id = r.u32()?;
        let body = match sub_op {
            MarketSubOp::BrowseListings => ClientMarketBody::BrowseListings {
                category: r.i8()?,
                grade: r.i8()?,
                min_sanc: r.i8()?,
                stat_kind: r.u8()?,
                stat_min: r.i32()?,
                max_price: r.i64()?,
                sort: r.u8()?,
                page: r.u16()?,
                items: r.item_filter()?,
            },
            MarketSubOp::BrowseBuyOrders => ClientMarketBody::BrowseBuyOrders {
                category: r.i8()?,
                page: r.u16()?,
                items: r.item_filter()?,
            },
            MarketSubOp::ItemPriceStats => ClientMarketBody::ItemPriceStats {
                item_index: r.i16()?,
                sanc_opt: r.i8()?,
            },
            MarketSubOp::MyDashboard => ClientMarketBody::MyDashboard,
            MarketSubOp::CreateListing => ClientMarketBody::CreateListing {
                source: r.u8()?,
                slot: r.u8()?,
                quantity: r.u16()?,
                unit_price: r.i64()?,
                duration_hours: r.u16()?,
            },
            MarketSubOp::BuyListing => ClientMarketBody::BuyListing {
                listing_id: r.i64()?,
                quantity: r.u16()?,
                extra_gold: r.i32()?,
            },
            MarketSubOp::CancelListing => ClientMarketBody::CancelListing { listing_id: r.i64()? },
            MarketSubOp::CreateBuyOrder => ClientMarketBody::CreateBuyOrder {
                item_index: r.i16()?,
                quantity: r.u16()?,
                unit_price: r.i64()?,
                duration_hours: r.u16()?,
                extra_gold: r.i32()?,
            },
            MarketSubOp::FillBuyOrder => ClientMarketBody::FillBuyOrder {
                order_id: r.i64()?,
                source: r.u8()?,
                slot: r.u8()?,
                quantity: r.u16()?,
            },
            MarketSubOp::CancelBuyOrder => ClientMarketBody::CancelBuyOrder { order_id: r.i64()? },
            MarketSubOp::ClaimDelivery => ClientMarketBody::ClaimDelivery { delivery_id: r.i64()? },
            MarketSubOp::DepositGold => ClientMarketBody::DepositGold {
                source: r.u8()?,
                amount: r.i32()?,
            },
            MarketSubOp::WithdrawGold => ClientMarketBody::WithdrawGold {
                dest: r.u8()?,
                amount: r.i32()?,
            },
            MarketSubOp::NotifyPush
            | MarketSubOp::UnclaimDelivery
            | MarketSubOp::RefundToWallet
            | MarketSubOp::RefundItemToDelivery => return None,
        };
        Some(Self { req_id, body })
    }

    /// Encodes a client `MSG_MarketReq` (`0x03F2`) frame (used by unit/integration tests).
    #[must_use]
    pub fn encode(&self, conn: u16, tick: u32) -> Option<Vec<u8>> {
        let mut out = begin_packet(MSG_MARKET_REQ_OPCODE, conn, tick);
        let sub_op = match &self.body {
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
        put_u8(&mut out, sub_op as u8);
        put_u32(&mut out, self.req_id);
        match &self.body {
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
            } => {
                put_i8(&mut out, *category);
                put_i8(&mut out, *grade);
                put_i8(&mut out, *min_sanc);
                put_u8(&mut out, *stat_kind);
                put_i32(&mut out, *stat_min);
                put_i64(&mut out, *max_price);
                put_u8(&mut out, *sort);
                put_u16(&mut out, *page);
                put_item_filter(&mut out, items);
            }
            ClientMarketBody::BrowseBuyOrders { category, page, items } => {
                put_i8(&mut out, *category);
                put_u16(&mut out, *page);
                put_item_filter(&mut out, items);
            }
            ClientMarketBody::ItemPriceStats { item_index, sanc_opt } => {
                put_i16(&mut out, *item_index);
                put_i8(&mut out, *sanc_opt);
            }
            ClientMarketBody::MyDashboard => {}
            ClientMarketBody::CreateListing {
                source,
                slot,
                quantity,
                unit_price,
                duration_hours,
            } => {
                put_u8(&mut out, *source);
                put_u8(&mut out, *slot);
                put_u16(&mut out, *quantity);
                put_i64(&mut out, *unit_price);
                put_u16(&mut out, *duration_hours);
            }
            ClientMarketBody::BuyListing {
                listing_id,
                quantity,
                extra_gold,
            } => {
                put_i64(&mut out, *listing_id);
                put_u16(&mut out, *quantity);
                put_i32(&mut out, *extra_gold);
            }
            ClientMarketBody::CancelListing { listing_id } => put_i64(&mut out, *listing_id),
            ClientMarketBody::CreateBuyOrder {
                item_index,
                quantity,
                unit_price,
                duration_hours,
                extra_gold,
            } => {
                put_i16(&mut out, *item_index);
                put_u16(&mut out, *quantity);
                put_i64(&mut out, *unit_price);
                put_u16(&mut out, *duration_hours);
                put_i32(&mut out, *extra_gold);
            }
            ClientMarketBody::FillBuyOrder {
                order_id,
                source,
                slot,
                quantity,
            } => {
                put_i64(&mut out, *order_id);
                put_u8(&mut out, *source);
                put_u8(&mut out, *slot);
                put_u16(&mut out, *quantity);
            }
            ClientMarketBody::CancelBuyOrder { order_id } => put_i64(&mut out, *order_id),
            ClientMarketBody::ClaimDelivery { delivery_id } => put_i64(&mut out, *delivery_id),
            ClientMarketBody::DepositGold { source, amount } => {
                put_u8(&mut out, *source);
                put_i32(&mut out, *amount);
            }
            ClientMarketBody::WithdrawGold { dest, amount } => {
                put_u8(&mut out, *dest);
                put_i32(&mut out, *amount);
            }
        }
        finish_packet(out)
    }
}

// ---------------------------------------------------------------- TMSrv <-> DBSrv Req Codec

impl DbMarketReq {
    #[must_use]
    pub fn encode(&self, tick: u32) -> Option<Vec<u8>> {
        let mut out = begin_packet(DB_MARKET_REQ_OPCODE, self.conn, tick);
        put_u32(&mut out, self.req_id);
        out.extend_from_slice(&self.account_name);
        out.extend_from_slice(&self.char_name);
        put_i8(&mut out, self.village);
        put_u8(&mut out, self.tax_pct);
        put_u8(&mut out, self.body.sub_op() as u8);
        match &self.body {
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
                put_i8(&mut out, *category);
                put_i8(&mut out, *grade);
                put_i8(&mut out, *min_sanc);
                put_u8(&mut out, *stat_kind);
                put_i32(&mut out, *stat_min);
                put_i64(&mut out, *max_price);
                put_u8(&mut out, *sort);
                put_u16(&mut out, *page);
                put_item_filter(&mut out, items);
            }
            DbMarketBody::BrowseBuyOrders { category, page, items } => {
                put_i8(&mut out, *category);
                put_u16(&mut out, *page);
                put_item_filter(&mut out, items);
            }
            DbMarketBody::ItemPriceStats { item_index, sanc_opt } => {
                put_i16(&mut out, *item_index);
                put_i8(&mut out, *sanc_opt);
            }
            DbMarketBody::MyDashboard => {}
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
                put_item(&mut out, *item);
                put_i16(&mut out, *category);
                put_i16(&mut out, *grade);
                put_u8(&mut out, u8::from(*is_stackable));
                put_u16(&mut out, *quantity);
                put_i64(&mut out, *unit_price);
                put_u16(&mut out, *duration_hours);
                put_u8(&mut out, *source);
                put_u8(&mut out, *slot);
                put_i32(&mut out, *fee_paid);
            }
            DbMarketBody::BuyListing {
                listing_id,
                quantity,
                extra_deposit,
            } => {
                put_i64(&mut out, *listing_id);
                put_u16(&mut out, *quantity);
                put_i64(&mut out, *extra_deposit);
            }
            DbMarketBody::CancelListing { listing_id } => put_i64(&mut out, *listing_id),
            DbMarketBody::CreateBuyOrder {
                item_index,
                category,
                quantity,
                unit_price,
                duration_hours,
                extra_deposit,
            } => {
                put_i16(&mut out, *item_index);
                put_i16(&mut out, *category);
                put_u16(&mut out, *quantity);
                put_i64(&mut out, *unit_price);
                put_u16(&mut out, *duration_hours);
                put_i64(&mut out, *extra_deposit);
            }
            DbMarketBody::FillBuyOrder {
                order_id,
                item,
                quantity,
                source,
                slot,
            } => {
                put_i64(&mut out, *order_id);
                put_item(&mut out, *item);
                put_u16(&mut out, *quantity);
                put_u8(&mut out, *source);
                put_u8(&mut out, *slot);
            }
            DbMarketBody::CancelBuyOrder { order_id } => put_i64(&mut out, *order_id),
            DbMarketBody::ClaimDelivery { delivery_id } => put_i64(&mut out, *delivery_id),
            DbMarketBody::DepositGold { source, amount } => {
                put_u8(&mut out, *source);
                put_i64(&mut out, *amount);
            }
            DbMarketBody::WithdrawGold { dest, amount } => {
                put_u8(&mut out, *dest);
                put_i64(&mut out, *amount);
            }
            DbMarketBody::UnclaimDelivery { delivery_id } => put_i64(&mut out, *delivery_id),
            DbMarketBody::RefundToWallet { amount } => put_i64(&mut out, *amount),
            DbMarketBody::RefundItemToDelivery { item, quantity } => {
                put_item(&mut out, *item);
                put_u16(&mut out, *quantity);
            }
        }
        finish_packet(out)
    }

    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < HEADER_SIZE {
            return None;
        }
        let conn = u16::from_le_bytes([raw[6], raw[7]]);
        let mut r = Reader::new(raw, HEADER_SIZE)?;
        let req_id = r.u32()?;
        let account_name = r.fixed::<ACCOUNTNAME_LENGTH>()?;
        let char_name = r.fixed::<NAME_LENGTH>()?;
        let village = r.i8()?;
        let tax_pct = r.u8()?;
        let sub_op = MarketSubOp::from_u8(r.u8()?)?;
        let body = match sub_op {
            MarketSubOp::BrowseListings => DbMarketBody::BrowseListings {
                category: r.i8()?,
                grade: r.i8()?,
                min_sanc: r.i8()?,
                stat_kind: r.u8()?,
                stat_min: r.i32()?,
                max_price: r.i64()?,
                sort: r.u8()?,
                page: r.u16()?,
                items: r.item_filter()?,
            },
            MarketSubOp::BrowseBuyOrders => DbMarketBody::BrowseBuyOrders {
                category: r.i8()?,
                page: r.u16()?,
                items: r.item_filter()?,
            },
            MarketSubOp::ItemPriceStats => DbMarketBody::ItemPriceStats {
                item_index: r.i16()?,
                sanc_opt: r.i8()?,
            },
            MarketSubOp::MyDashboard => DbMarketBody::MyDashboard,
            MarketSubOp::CreateListing => DbMarketBody::CreateListing {
                item: r.item()?,
                category: r.i16()?,
                grade: r.i16()?,
                is_stackable: r.u8()? != 0,
                quantity: r.u16()?,
                unit_price: r.i64()?,
                duration_hours: r.u16()?,
                source: r.u8()?,
                slot: r.u8()?,
                fee_paid: r.i32()?,
            },
            MarketSubOp::BuyListing => DbMarketBody::BuyListing {
                listing_id: r.i64()?,
                quantity: r.u16()?,
                extra_deposit: r.i64()?,
            },
            MarketSubOp::CancelListing => DbMarketBody::CancelListing { listing_id: r.i64()? },
            MarketSubOp::CreateBuyOrder => DbMarketBody::CreateBuyOrder {
                item_index: r.i16()?,
                category: r.i16()?,
                quantity: r.u16()?,
                unit_price: r.i64()?,
                duration_hours: r.u16()?,
                extra_deposit: r.i64()?,
            },
            MarketSubOp::FillBuyOrder => DbMarketBody::FillBuyOrder {
                order_id: r.i64()?,
                item: r.item()?,
                quantity: r.u16()?,
                source: r.u8()?,
                slot: r.u8()?,
            },
            MarketSubOp::CancelBuyOrder => DbMarketBody::CancelBuyOrder { order_id: r.i64()? },
            MarketSubOp::ClaimDelivery => DbMarketBody::ClaimDelivery { delivery_id: r.i64()? },
            MarketSubOp::DepositGold => DbMarketBody::DepositGold {
                source: r.u8()?,
                amount: r.i64()?,
            },
            MarketSubOp::WithdrawGold => DbMarketBody::WithdrawGold {
                dest: r.u8()?,
                amount: r.i64()?,
            },
            MarketSubOp::UnclaimDelivery => DbMarketBody::UnclaimDelivery { delivery_id: r.i64()? },
            MarketSubOp::RefundToWallet => DbMarketBody::RefundToWallet { amount: r.i64()? },
            MarketSubOp::RefundItemToDelivery => DbMarketBody::RefundItemToDelivery {
                item: r.item()?,
                quantity: r.u16()?,
            },
            MarketSubOp::NotifyPush => return None,
        };
        Some(Self {
            conn,
            req_id,
            account_name,
            char_name,
            village,
            tax_pct,
            body,
        })
    }
}

// ---------------------------------------------------------------- DBSrv -> TMSrv Resp Codec

impl DbMarketResp {
    #[must_use]
    pub fn encode(&self, tick: u32) -> Option<Vec<u8>> {
        let mut out = begin_packet(DB_MARKET_RESP_OPCODE, self.conn, tick);
        put_u32(&mut out, self.req_id);
        put_u8(&mut out, self.sub_op as u8);
        put_u8(&mut out, self.status as u8);
        out.extend_from_slice(&self.account_name);
        put_i8(&mut out, self.village);
        put_u8(&mut out, self.tax_pct);
        put_i64(&mut out, self.tax_paid);
        put_i64(&mut out, self.wallet_balance);
        put_i64(&mut out, self.aux_gold);
        put_u8(&mut out, self.aux_source);
        put_u8(&mut out, self.aux_slot);
        put_item(&mut out, self.aux_item);
        put_u16(&mut out, self.aux_qty);
        put_i64(&mut out, self.aux_delivery_id);
        let body_len = u16::try_from(self.client_body.len()).ok()?;
        put_u16(&mut out, body_len);
        out.extend_from_slice(&self.client_body);
        finish_packet(out)
    }

    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < HEADER_SIZE {
            return None;
        }
        let conn = u16::from_le_bytes([raw[6], raw[7]]);
        let mut r = Reader::new(raw, HEADER_SIZE)?;
        let req_id = r.u32()?;
        let sub_op = MarketSubOp::from_u8(r.u8()?)?;
        let status = MarketStatus::from_u8(r.u8()?);
        let account_name = r.fixed::<ACCOUNTNAME_LENGTH>()?;
        let village = r.i8()?;
        let tax_pct = r.u8()?;
        let tax_paid = r.i64()?;
        let wallet_balance = r.i64()?;
        let aux_gold = r.i64()?;
        let aux_source = r.u8()?;
        let aux_slot = r.u8()?;
        let aux_item = r.item()?;
        let aux_qty = r.u16()?;
        let aux_delivery_id = r.i64()?;
        let body_len = usize::from(r.u16()?);
        let client_body = r.take(body_len)?.to_vec();
        Some(Self {
            conn,
            req_id,
            sub_op,
            status,
            account_name,
            village,
            tax_pct,
            tax_paid,
            wallet_balance,
            aux_gold,
            aux_source,
            aux_slot,
            aux_item,
            aux_qty,
            aux_delivery_id,
            client_body,
        })
    }
}

// ---------------------------------------------------------------- DBSrv -> TMSrv Notify Codec

impl DbMarketNotify {
    #[must_use]
    pub fn encode(&self, tick: u32) -> Option<Vec<u8>> {
        let mut out = begin_packet(DB_MARKET_NOTIFY_OPCODE, self.conn, tick);
        out.extend_from_slice(&self.account_name);
        put_u8(&mut out, self.kind);
        put_u8(&mut out, self.sanc);
        put_i16(&mut out, self.item_index);
        put_u16(&mut out, self.quantity);
        put_i64(&mut out, self.amount_gold);
        put_i64(&mut out, self.wallet_balance);
        finish_packet(out)
    }

    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < HEADER_SIZE {
            return None;
        }
        let conn = u16::from_le_bytes([raw[6], raw[7]]);
        let mut r = Reader::new(raw, HEADER_SIZE)?;
        Some(Self {
            conn,
            account_name: r.fixed::<ACCOUNTNAME_LENGTH>()?,
            kind: r.u8()?,
            sanc: r.u8()?,
            item_index: r.i16()?,
            quantity: r.u16()?,
            amount_gold: r.i64()?,
            wallet_balance: r.i64()?,
        })
    }
}

// ---------------------------------------------------------------- Client Response Builders

/// Wraps a `client_body` into a full `MSG_MarketResp` (`0x03F3`) frame ready to send to `conn`.
#[must_use]
pub fn encode_client_market_resp(
    conn: u16,
    tick: u32,
    sub_op: MarketSubOp,
    status: MarketStatus,
    city_tax_pct: u8,
    req_id: u32,
    wallet_balance: i64,
    client_body: &[u8],
) -> Option<Vec<u8>> {
    let mut out = begin_packet(MSG_MARKET_RESP_OPCODE, conn, tick);
    put_u8(&mut out, sub_op as u8);
    put_u8(&mut out, status as u8);
    put_u8(&mut out, city_tax_pct);
    put_u8(&mut out, 0);
    put_u32(&mut out, req_id);
    put_i64(&mut out, wallet_balance);
    out.extend_from_slice(client_body);
    finish_packet(out)
}

pub fn encode_listing_wire(out: &mut Vec<u8>, row: &ListingWire) {
    put_i64(out, row.id);
    put_item(out, row.item);
    put_u8(out, row.sanc);
    put_u8(out, row.grade);
    put_u8(out, row.category);
    put_u8(out, u8::from(row.is_stackable));
    put_u16(out, row.quantity_left);
    put_i64(out, row.unit_price);
    put_u32(out, row.expires_in_secs);
    out.extend_from_slice(&row.seller_name);
}

pub fn encode_buy_order_wire(out: &mut Vec<u8>, row: &BuyOrderWire) {
    put_i64(out, row.id);
    put_i16(out, row.item_index);
    put_u8(out, row.category);
    put_u8(out, 0);
    put_u16(out, row.quantity);
    put_u16(out, row.quantity_filled);
    put_i64(out, row.unit_price);
    put_u32(out, row.expires_in_secs);
    out.extend_from_slice(&row.buyer_name);
}

pub fn encode_delivery_wire(out: &mut Vec<u8>, row: &DeliveryWire) {
    put_i64(out, row.id);
    put_item(out, row.item);
    put_u16(out, row.quantity);
    put_u8(out, row.source_kind);
    put_u32(out, row.age_secs);
}

pub fn encode_sale_history_wire(out: &mut Vec<u8>, row: &SaleHistoryWire) {
    put_i16(out, row.item_index);
    put_u8(out, row.sanc);
    put_u8(out, row.flags);
    put_u16(out, row.quantity);
    put_i64(out, row.unit_price);
    put_i64(out, row.total_price);
    put_u32(out, row.age_secs);
}

#[must_use]
pub fn encode_browse_listings_body(total: u32, page: u16, rows: &[ListingWire]) -> Vec<u8> {
    let n = rows.len().min(MARKET_PAGE_SIZE);
    let mut out = Vec::with_capacity(8 + n * 50);
    put_u32(&mut out, total);
    put_u16(&mut out, page);
    put_u16(&mut out, n as u16);
    for r in &rows[..n] {
        encode_listing_wire(&mut out, r);
    }
    out
}

#[must_use]
pub fn encode_browse_buy_orders_body(total: u32, page: u16, rows: &[BuyOrderWire]) -> Vec<u8> {
    let n = rows.len().min(MARKET_PAGE_SIZE);
    let mut out = Vec::with_capacity(8 + n * 44);
    put_u32(&mut out, total);
    put_u16(&mut out, page);
    put_u16(&mut out, n as u16);
    for r in &rows[..n] {
        encode_buy_order_wire(&mut out, r);
    }
    out
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn encode_price_stats_body(
    item_index: i16,
    sanc_filter: i8,
    lowest_active_price: i64,
    active_listing_count: u32,
    highest_buy_order_price: i64,
    highest_buy_order_id: i64,
    highest_buy_order_remaining: u32,
    avg_price_7d: i64,
    avg_price_30d: i64,
    volume_7d: u32,
    recent_sales: &[SaleHistoryWire],
) -> Vec<u8> {
    let n = recent_sales.len().min(20);
    let mut out = Vec::with_capacity(60 + n * 26);
    put_i16(&mut out, item_index);
    put_i8(&mut out, sanc_filter);
    put_u8(&mut out, 0);
    put_i64(&mut out, lowest_active_price);
    put_u32(&mut out, active_listing_count);
    put_i64(&mut out, highest_buy_order_price);
    put_i64(&mut out, highest_buy_order_id);
    put_u32(&mut out, highest_buy_order_remaining);
    put_i64(&mut out, avg_price_7d);
    put_i64(&mut out, avg_price_30d);
    put_u32(&mut out, volume_7d);
    put_u16(&mut out, n as u16);
    for s in &recent_sales[..n] {
        encode_sale_history_wire(&mut out, s);
    }
    out
}

#[must_use]
pub fn encode_dashboard_body(
    listings: &[ListingWire],
    buy_orders: &[BuyOrderWire],
    deliveries: &[DeliveryWire],
    history: &[SaleHistoryWire],
) -> Vec<u8> {
    let nl = listings.len().min(20);
    let nb = buy_orders.len().min(10);
    let nd = deliveries.len().min(50);
    let nh = history.len().min(20);
    let mut out = Vec::with_capacity(8 + nl * 50 + nb * 44 + nd * 23 + nh * 26);
    put_u16(&mut out, nl as u16);
    put_u16(&mut out, nb as u16);
    put_u16(&mut out, nd as u16);
    put_u16(&mut out, nh as u16);
    for r in &listings[..nl] {
        encode_listing_wire(&mut out, r);
    }
    for r in &buy_orders[..nb] {
        encode_buy_order_wire(&mut out, r);
    }
    for r in &deliveries[..nd] {
        encode_delivery_wire(&mut out, r);
    }
    for r in &history[..nh] {
        encode_sale_history_wire(&mut out, r);
    }
    out
}

#[must_use]
pub fn encode_mutation_ack_body(primary_id: i64, amount_gold: i64, aux_gold: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    put_i64(&mut out, primary_id);
    put_i64(&mut out, amount_gold);
    put_i64(&mut out, aux_gold);
    out
}

#[must_use]
pub fn encode_notify_push_body(kind: u8, sanc: u8, item_index: i16, quantity: u16, amount_gold: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(14);
    put_u8(&mut out, kind);
    put_u8(&mut out, sanc);
    put_i16(&mut out, item_index);
    put_u16(&mut out, quantity);
    put_i64(&mut out, amount_gold);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::types::ItemEffect;

    #[test]
    fn roundtrip_client_and_db_packets_within_max_size() {
        let req = ClientMarketReq {
            req_id: 42,
            body: ClientMarketBody::BrowseListings {
                category: 1,
                grade: 4,
                min_sanc: 11,
                stat_kind: 1,
                stat_min: 72,
                max_price: 5_000_000_000,
                sort: 2,
                page: 3,
                items: ItemFilterWire::Ids(vec![2491, 2492, 413]),
            },
        };
        let raw = req.encode(7, 1000).expect("encode client req");
        assert_eq!(ClientMarketReq::decode(&raw), Some(req));

        let item = Item::new(
            2491,
            [
                ItemEffect { effect: 43, value: 238 },
                ItemEffect { effect: 2, value: 72 },
                ItemEffect { effect: 42, value: 10 },
            ],
        );
        let dbreq = DbMarketReq {
            conn: 12,
            req_id: 99,
            account_name: copy_fixed_name("ALICE01"),
            char_name: copy_fixed_name("Alice"),
            village: 0,
            tax_pct: 5,
            body: DbMarketBody::CreateListing {
                item,
                category: 1,
                grade: 4,
                is_stackable: false,
                quantity: 1,
                unit_price: 3_500_000_000,
                duration_hours: 48,
                source: 0,
                slot: 3,
                fee_paid: 5_000_000,
            },
        };
        let dbraw = dbreq.encode(500).expect("encode db req");
        assert_eq!(DbMarketReq::decode(&dbraw), Some(dbreq));

        // Worst-case dashboard must stay well below MAX_MESSAGE_SIZE (8192).
        let listings: Vec<ListingWire> = (0..20)
            .map(|i| ListingWire {
                id: i,
                item,
                sanc: 12,
                grade: 4,
                category: 1,
                is_stackable: false,
                quantity_left: 1,
                unit_price: 3_500_000_000,
                expires_in_secs: 86_400,
                seller_name: copy_fixed_name("Vendedor"),
            })
            .collect();
        let orders: Vec<BuyOrderWire> = (0..10)
            .map(|i| BuyOrderWire {
                id: i,
                item_index: 413,
                category: 4,
                quantity: 100,
                quantity_filled: 25,
                unit_price: 2_000_000,
                expires_in_secs: 86_400,
                buyer_name: copy_fixed_name("Comprador"),
            })
            .collect();
        let deliveries: Vec<DeliveryWire> = (0..50)
            .map(|i| DeliveryWire {
                id: i,
                item,
                quantity: 1,
                source_kind: 0,
                age_secs: 120,
            })
            .collect();
        let history: Vec<SaleHistoryWire> = (0..20)
            .map(|_| SaleHistoryWire {
                item_index: 413,
                sanc: 0,
                flags: 2,
                quantity: 20,
                unit_price: 2_000_000,
                total_price: 40_000_000,
                age_secs: 600,
            })
            .collect();
        let dash = encode_dashboard_body(&listings, &orders, &deliveries, &history);
        let resp = DbMarketResp {
            conn: 12,
            req_id: 1,
            sub_op: MarketSubOp::MyDashboard,
            status: MarketStatus::Ok,
            account_name: copy_fixed_name("ALICE01"),
            village: 0,
            tax_pct: 5,
            tax_paid: 0,
            wallet_balance: 5_000_000_000,
            aux_gold: 0,
            aux_source: 0,
            aux_slot: 0,
            aux_item: Item::empty(),
            aux_qty: 0,
            aux_delivery_id: 0,
            client_body: dash,
        };
        let encoded = resp.encode(123).expect("dashboard fits MAX_MESSAGE_SIZE");
        assert!(encoded.len() < 4096, "unexpected size {}", encoded.len());
        assert_eq!(DbMarketResp::decode(&encoded), Some(resp));
    }
}
