//! Trade runtime state, `UserTradeState`, sink trait, and helpers for Slice 16 (`handlers/trade/*.cpp`).

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::decode_item;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::send_client_message;
use crate::items::date::ItemDate;
use crate::packets::trade_wire::MSG_TRADE_SIZE;
use crate::packets::{copy_cstr_prefix, wr_i16};
use crate::systems::item_handlers_state::{
    EXP_IMPOSTO_CAP_ZONE, MAX_COIN_CAP, NN_CANT_GET_MORE_THAN_2G, NN_CANT_WHEN_AUTO_TRADE, NN_NOT_ENOUGH_MONEY,
};
use crate::systems::session_lifecycle::remove_trade;
use crate::systems::session_state::{SessionContext, SessionSink};
pub use crate::systems::trade_soa::TradeSlotSoA;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_TRADE, MAX_USER};

pub const EF_NOTRADE: u8 = 111;

pub const NN_WRONG_TRADE_PACKET1: i32 = 80;
pub const NN_ONLY_WITH_GUILD_MASTER: i32 = 81;
pub const NN_ALREADY_TRADING: i32 = 82;
pub const NN_HAVENT_MONEY_SO_MUCH: i32 = 83;
pub const NN_OPPONENT_HAVENT_MONEY: i32 = 84;
pub const NN_EACH_OF_YOU_HAVENT_SPACE: i32 = 85;
pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_OPPONENT_HAVE_NO_SPACE_TO: i32 = 87;
pub const NN_HE_IS_NOT_MERCHANT: i32 = 115;
pub const NN_DENY_WHISPER: i32 = 165;
pub const NN_ITEM_SOLD: i32 = 171;
pub const NN_ONLY_VILLAGE: i32 = 172;
pub const NN_ONLY_SUNDAY: i32 = 266;
pub const NN_CANT_TRADE_PKMODE: i32 = 331;
pub const NN_CANT_MOVE_ITEM: i32 = 379;
pub const NN_NEWBIEEVENTSERVER: i32 = 492;
pub const TRADE_MAX_CARRY_USABLE: usize = MAX_CARRY - 4;

pub(crate) const SHARED_MAX_COIN_CAP: i64 = MAX_COIN_CAP;
pub(crate) const SHARED_IMPOSTO_CAP: i64 = EXP_IMPOSTO_CAP_ZONE;
pub(crate) const SHARED_NN_CANT_GET_MORE_THAN_2G: i32 = NN_CANT_GET_MORE_THAN_2G;
pub(crate) const SHARED_NN_CANT_WHEN_AUTO_TRADE: i32 = NN_CANT_WHEN_AUTO_TRADE;
pub(crate) const SHARED_NN_NOT_ENOUGH_MONEY: i32 = NN_NOT_ENOUGH_MONEY;

/// Host boundary extending `SessionSink` for Slice 16 audit logs.
pub trait TradeHandlerSink: SessionSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32);
}

/// Deterministic wall-date and server flags consumed by trade handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeHandlerConfig {
    pub today: ItemDate,
    pub g_week: i32,
    pub g_torre_state: i32,
    pub enable_test_hooks: bool,
}

impl Default for TradeHandlerConfig {
    fn default() -> Self {
        Self {
            today: ItemDate {
                year: 2026,
                month: 3,
                day: 15,
            },
            g_week: 1,
            g_torre_state: 0,
            enable_test_hooks: true,
        }
    }
}

/// Exact `156B` `MSG_Trade` wire state stored per user for byte-accurate `memcmp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserTradeState {
    pub raw: [u8; MSG_TRADE_SIZE],
}

impl Default for UserTradeState {
    fn default() -> Self {
        let mut s = Self {
            raw: [0u8; MSG_TRADE_SIZE],
        };
        s.raw[132..132 + MAX_TRADE].fill(0xff);
        s
    }
}

impl UserTradeState {
    /// Resets `raw` to match `Server.cpp::RemoveTrade` (`memset 0` + `CarryPos = -1`).
    #[inline]
    pub fn reset(&mut self) {
        self.raw.fill(0);
        self.raw[132..132 + MAX_TRADE].fill(0xff);
    }

    /// Reads item index `i` (`0..15`) directly without decoding full `Item`.
    #[must_use]
    #[inline]
    pub fn item_index(&self, i: usize) -> i16 {
        let off = 12 + i * ITEM_SIZE;
        i16::from_le_bytes([self.raw[off], self.raw[off + 1]])
    }

    /// Reads item slot `i` (`0..15`) from the buffered offer.
    #[must_use]
    #[inline]
    pub fn item(&self, i: usize) -> Item {
        let off = 12 + i * ITEM_SIZE;
        decode_item(&self.raw[off..off + ITEM_SIZE])
    }

    /// Reads all 15 offer items into a fixed array.
    #[must_use]
    pub fn items_array(&self) -> [Item; MAX_TRADE] {
        let mut out = [Item::empty(); MAX_TRADE];
        for (i, dst) in out.iter_mut().enumerate() {
            *dst = self.item(i);
        }
        out
    }

    #[must_use]
    #[inline]
    pub fn carry_pos(&self, i: usize) -> i8 {
        self.raw[132 + i] as i8
    }

    #[must_use]
    #[inline]
    pub fn trade_money(&self) -> i32 {
        i32::from_le_bytes([self.raw[148], self.raw[149], self.raw[150], self.raw[151]])
    }

    #[inline]
    pub fn set_trade_money(&mut self, coin: i32) {
        self.raw[148..152].copy_from_slice(&coin.to_le_bytes());
    }

    #[must_use]
    #[inline]
    pub fn my_check(&self) -> u8 {
        self.raw[152]
    }

    #[inline]
    pub fn set_my_check(&mut self, check: u8) {
        self.raw[152] = check;
    }

    #[must_use]
    #[inline]
    pub fn opponent_id(&self) -> u16 {
        u16::from_le_bytes([self.raw[154], self.raw[155]])
    }

    /// Encodes `raw` modified cleanly for forwarding to `opponent_conn`.
    #[must_use]
    #[inline]
    pub fn forward_frame(src: &[u8], to_conn: i16, from_conn: u16) -> [u8; MSG_TRADE_SIZE] {
        let mut out = [0u8; MSG_TRADE_SIZE];
        out.copy_from_slice(&src[..MSG_TRADE_SIZE]);
        wr_i16(&mut out, 6, to_conn);
        out[154..156].copy_from_slice(&from_conn.to_le_bytes());
        out
    }
}

/// Persistent Slice 16 runtime state with zero-alloc log scratch buffers.
#[derive(Debug, Clone)]
pub struct TradeRuntimeState {
    pub cfg: TradeHandlerConfig,
    pub user_trades: Vec<UserTradeState>,
    pub log_buf: Box<[u8; 2048]>,
    pub code_buf1: Box<[u8; 256]>,
    pub code_buf2: Box<[u8; 256]>,
}

impl Default for TradeRuntimeState {
    fn default() -> Self {
        Self::with_capacity(MAX_USER)
    }
}

impl TradeRuntimeState {
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        Self {
            cfg: TradeHandlerConfig::default(),
            user_trades: vec![UserTradeState::default(); user_cap.min(MAX_USER)],
            log_buf: Box::new([0u8; 2048]),
            code_buf1: Box::new([0u8; 256]),
            code_buf2: Box::new([0u8; 256]),
        }
    }
}

/// Mutable Slice 16 trade handler context borrowing session/world state.
pub struct TradeContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub guild_imposto_id: &'a [usize; MAX_GUILDZONE],
    pub state: &'a mut TradeRuntimeState,
    pub slot_soa: Option<&'a mut TradeSlotSoA>,
}

/// Clears both `UserSessionExt` and `UserTradeState` trade/autotrade state (`Server.cpp::RemoveTrade`).
pub fn remove_trade_full(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    if let Some(ut) = ctx.state.user_trades.get_mut(conn) {
        ut.reset();
    }
    remove_trade(ctx.sess, sink, conn);
}

#[inline]
pub(crate) fn send_lang_msg(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize, id: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    if let Some(raw) = ctx.sess.world.lang.get_raw(id) {
        let mut buf = [0u8; 128];
        let n = raw.len().min(buf.len());
        buf[..n].copy_from_slice(&raw[..n]);
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, &buf[..n]));
    }
}

#[inline]
pub(crate) fn emit_trade_log(
    msg_b: &[u8],
    tag_raw: &[u8],
    ip: u32,
    is_item_log: bool,
    sink: &mut dyn TradeHandlerSink,
) {
    let tag_b = cstr_bytes(tag_raw);
    match (core::str::from_utf8(msg_b), core::str::from_utf8(tag_b)) {
        (Ok(ms), Ok(ts)) => {
            if is_item_log {
                sink.on_item_log(ms, ts, ip);
            } else {
                sink.on_user_log(ms, ts, ip);
            }
        }
        _ => {
            let ms = String::from_utf8_lossy(msg_b);
            let ts = String::from_utf8_lossy(tag_b);
            if is_item_log {
                sink.on_item_log(&ms, &ts, ip);
            } else {
                sink.on_user_log(&ms, &ts, ip);
            }
        }
    }
}

#[inline]
pub(crate) fn format_code1_len(ctx: &mut TradeContext<'_, '_, '_>, item: &Item) -> usize {
    let list = ctx.sess.world.item_list;
    crate::items::visual::write_item_code_buf_len(item, list, &mut *ctx.state.code_buf1)
}

#[inline]
pub(crate) fn copy_title_z(dst: &mut [u8], src: &[u8]) {
    copy_cstr_prefix(dst, src);
}
