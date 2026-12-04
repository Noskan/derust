//! Length-checked little-endian wire codecs for Slice 16 player trade & vendor stall handlers (`Basedef.h`).

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::types::Item;

use crate::packets::client_packets::{rd_i16, rd_i32, rd_u16, rd_u32};
use crate::packets::{wr_i16, wr_i32, wr_u16, write_header};
use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};
use crate::tables::{MAX_AUTOTRADE, MAX_AUTOTRADETITLE, MAX_TRADE};

/// Verified `Basedef.h` wire opcodes for Slice 16 trade & autotrade handlers.
pub const MSG_TRADING_ITEM_OPCODE: i16 = 118 | FLAG_CLIENT2GAME | FLAG_GAME2CLIENT;
pub const MSG_REQ_SHOP_LIST_OPCODE: i16 = 123 | FLAG_CLIENT2GAME;
pub const MSG_TRADE_OPCODE: i16 = 131 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_QUIT_TRADE_OPCODE: i16 = 132 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_CNF_CHECK_OPCODE: i16 = 134 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_DEPRIVATE_OPCODE: i16 = 140 | FLAG_CLIENT2GAME;
pub const MSG_REQ_BUY_OPCODE: i16 = 152 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_REQ_TRADE_LIST_OPCODE: i16 = 154 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_ITEM_SOLD_OPCODE: i16 = 155 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;

/// Exact C++17 wire sizes verified against `legacy_tmsrv_slice16_bench --sizes`.
pub const MSG_REQ_SHOP_LIST_SIZE: usize = 16;
pub const MSG_TRADING_ITEM_SIZE: usize = 20;
pub const MSG_STANDARD_PARM2_SIZE: usize = 20;
pub const MSG_REQ_BUY_SIZE: usize = 36;
pub const MSG_TRADE_SIZE: usize = 156;
pub const MSG_SEND_AUTO_TRADE_WIRE_SIZE: usize = 196;

/// Decoded `MSG_REQShopList` (`16B`: `TargetID@12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgReqShopListWire {
    pub target_id: u16,
}

impl MsgReqShopListWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_REQ_SHOP_LIST_SIZE {
            return None;
        }
        Some(Self {
            target_id: rd_u16(raw, 12),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_REQ_SHOP_LIST_SIZE] {
        let mut out = [0u8; MSG_REQ_SHOP_LIST_SIZE];
        write_header(
            &mut out,
            MSG_REQ_SHOP_LIST_SIZE as u16,
            MSG_REQ_SHOP_LIST_OPCODE,
            id,
            tick,
        );
        wr_u16(&mut out, 12, self.target_id);
        out
    }
}

/// Decoded `MSG_TradingItem` (`20B`: `DestPlace@12, DestSlot@13, SrcPlace@14, SrcSlot@15, WarpID@16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgTradingItemWire {
    pub dest_place: u8,
    pub dest_slot: u8,
    pub src_place: u8,
    pub src_slot: u8,
    pub warp_id: u16,
}

impl MsgTradingItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_TRADING_ITEM_SIZE {
            return None;
        }
        Some(Self {
            dest_place: raw[12],
            dest_slot: raw[13],
            src_place: raw[14],
            src_slot: raw[15],
            warp_id: rd_u16(raw, 16),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_TRADING_ITEM_SIZE] {
        let mut out = [0u8; MSG_TRADING_ITEM_SIZE];
        write_header(
            &mut out,
            MSG_TRADING_ITEM_SIZE as u16,
            MSG_TRADING_ITEM_OPCODE,
            id,
            tick,
        );
        out[12] = self.dest_place;
        out[13] = self.dest_slot;
        out[14] = self.src_place;
        out[15] = self.src_slot;
        wr_u16(&mut out, 16, self.warp_id);
        out
    }
}

/// Decoded `MSG_ReqBuy` (`36B`: `Pos@12, TargetID@16, Price@20, Tax@24, item@28..36`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgReqBuyWire {
    pub pos: i32,
    pub target_id: u16,
    pub price: i32,
    pub tax: i32,
    pub item: Item,
}

impl MsgReqBuyWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_REQ_BUY_SIZE {
            return None;
        }
        let item = decode_item(&raw[28..28 + ITEM_SIZE]);
        Some(Self {
            pos: rd_i32(raw, 12),
            target_id: rd_u16(raw, 16),
            price: rd_i32(raw, 20),
            tax: rd_i32(raw, 24),
            item,
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_REQ_BUY_SIZE] {
        let mut out = [0u8; MSG_REQ_BUY_SIZE];
        write_header(&mut out, MSG_REQ_BUY_SIZE as u16, MSG_REQ_BUY_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.pos);
        wr_u16(&mut out, 16, self.target_id);
        wr_i32(&mut out, 20, self.price);
        wr_i32(&mut out, 24, self.tax);
        encode_item(&self.item, &mut out[28..28 + ITEM_SIZE]);
        out
    }
}

/// Decoded `MSG_SendAutoTrade` (`196B`: `Title@12, Item@36, CarryPos@132, Coin@144, Tax@192, Index@194`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSendAutoTradeWire {
    pub title: [u8; MAX_AUTOTRADETITLE],
    pub items: [Item; MAX_AUTOTRADE],
    pub carry_pos: [i8; MAX_AUTOTRADE],
    pub coin: [i32; MAX_AUTOTRADE],
    pub tax: i16,
    pub index: i16,
}

impl MsgSendAutoTradeWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_SEND_AUTO_TRADE_WIRE_SIZE {
            return None;
        }
        let mut title = [0u8; MAX_AUTOTRADETITLE];
        title.copy_from_slice(&raw[12..36]);
        let mut items = [Item::empty(); MAX_AUTOTRADE];
        let mut carry_pos = [0i8; MAX_AUTOTRADE];
        let mut coin = [0i32; MAX_AUTOTRADE];
        for i in 0..MAX_AUTOTRADE {
            let ioff = 36 + i * ITEM_SIZE;
            items[i] = decode_item(&raw[ioff..ioff + ITEM_SIZE]);
            carry_pos[i] = raw[132 + i] as i8;
            coin[i] = rd_i32(raw, 144 + i * 4);
        }
        Some(Self {
            title,
            items,
            carry_pos,
            coin,
            tax: rd_i16(raw, 192),
            index: rd_i16(raw, 194),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, opcode: i16, id: i16, tick: u32) -> [u8; MSG_SEND_AUTO_TRADE_WIRE_SIZE] {
        let mut out = [0u8; MSG_SEND_AUTO_TRADE_WIRE_SIZE];
        write_header(&mut out, MSG_SEND_AUTO_TRADE_WIRE_SIZE as u16, opcode, id, tick);
        out[12..36].copy_from_slice(&self.title);
        for i in 0..MAX_AUTOTRADE {
            let ioff = 36 + i * ITEM_SIZE;
            encode_item(&self.items[i], &mut out[ioff..ioff + ITEM_SIZE]);
            out[132 + i] = self.carry_pos[i] as u8;
            wr_i32(&mut out, 144 + i * 4, self.coin[i]);
        }
        wr_i16(&mut out, 192, self.tax);
        wr_i16(&mut out, 194, self.index);
        out
    }
}

/// Decoded `MSG_Trade` (`156B`: `Item[15]@12, CarryPos[15]@132, TradeMoney@148, MyCheck@152, OpponentID@154`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgTradeWire {
    pub key_word: u8,
    pub check_sum: u8,
    pub client_tick: u32,
    pub items: [Item; MAX_TRADE],
    pub carry_pos: [i8; MAX_TRADE],
    pub trade_money: i32,
    pub my_check: u8,
    pub opponent_id: u16,
}

impl MsgTradeWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_TRADE_SIZE {
            return None;
        }
        let mut items = [Item::empty(); MAX_TRADE];
        let mut carry_pos = [0i8; MAX_TRADE];
        for i in 0..MAX_TRADE {
            let ioff = 12 + i * ITEM_SIZE;
            items[i] = decode_item(&raw[ioff..ioff + ITEM_SIZE]);
            carry_pos[i] = raw[132 + i] as i8;
        }
        Some(Self {
            key_word: raw[2],
            check_sum: raw[3],
            client_tick: rd_u32(raw, 8),
            items,
            carry_pos,
            trade_money: rd_i32(raw, 148),
            my_check: raw[152],
            opponent_id: rd_u16(raw, 154),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16) -> [u8; MSG_TRADE_SIZE] {
        let mut out = [0u8; MSG_TRADE_SIZE];
        write_header(&mut out, MSG_TRADE_SIZE as u16, MSG_TRADE_OPCODE, id, self.client_tick);
        out[2] = self.key_word;
        out[3] = self.check_sum;
        for i in 0..MAX_TRADE {
            let ioff = 12 + i * ITEM_SIZE;
            encode_item(&self.items[i], &mut out[ioff..ioff + ITEM_SIZE]);
            out[132 + i] = self.carry_pos[i] as u8;
        }
        wr_i32(&mut out, 148, self.trade_money);
        out[152] = self.my_check;
        wr_u16(&mut out, 154, self.opponent_id);
        out
    }
}

/// Encodes `MSG_STANDARDPARM2` (`20B`: `Parm1@12, Parm2@16`) such as `_MSG_ItemSold`.
#[must_use]
#[inline]
pub fn encode_standard_parm2(
    msg_type: i16,
    id: i16,
    tick: u32,
    parm1: i32,
    parm2: i32,
) -> [u8; MSG_STANDARD_PARM2_SIZE] {
    let mut out = [0u8; MSG_STANDARD_PARM2_SIZE];
    write_header(&mut out, MSG_STANDARD_PARM2_SIZE as u16, msg_type, id, tick);
    wr_i32(&mut out, 12, parm1);
    wr_i32(&mut out, 16, parm2);
    out
}
