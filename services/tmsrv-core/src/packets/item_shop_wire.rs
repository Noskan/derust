//! Length-checked little-endian wire packet codecs for Slice 15 ground-item and shop packets (`Basedef.h`).

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::encode_item;
use dbsrv_core::protocol::types::Item;

use crate::packets::client_packets::{rd_i16, rd_i32, rd_u16, rd_u32};
use crate::packets::item_wire::{
    MSG_BUY_OPCODE, MSG_CNF_DROP_ITEM_OPCODE, MSG_CNF_GET_ITEM_OPCODE, MSG_DROP_ITEM_OPCODE, MSG_GET_ITEM_OPCODE,
    MSG_SELL_OPCODE,
};
use crate::packets::{wr_i16, wr_i32, wr_u16, write_header};
use crate::tables::MSG_DECAY_ITEM_OPCODE;

/// Exact C++17 wire frame byte lengths (`legacy_tmsrv_slice15_bench --sizes`).
pub const MSG_DECAY_ITEM_SIZE: usize = 16;
pub const MSG_SELL_SIZE: usize = 20;
pub const MSG_BUY_SIZE: usize = 24;
pub const MSG_CNF_DROP_ITEM_SIZE: usize = 28;
pub const MSG_GET_ITEM_SIZE: usize = 28;
pub const MSG_CNF_GET_ITEM_SIZE: usize = 28;
pub const MSG_DROP_ITEM_SIZE: usize = 32;

/// Decoded `MSG_DropItem` (`32B`: `SourType@12, SourPos@16, Rotate@20, GridX@24, GridY@26, ItemID@28`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDropItemWire {
    pub sour_type: i32,
    pub sour_pos: i32,
    pub rotate: i32,
    pub grid_x: u16,
    pub grid_y: u16,
    pub item_id: u16,
}

impl MsgDropItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_DROP_ITEM_SIZE {
            return None;
        }
        Some(Self {
            sour_type: rd_i32(raw, 12),
            sour_pos: rd_i32(raw, 16),
            rotate: rd_i32(raw, 20),
            grid_x: rd_u16(raw, 24),
            grid_y: rd_u16(raw, 26),
            item_id: rd_u16(raw, 28),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_DROP_ITEM_SIZE] {
        let mut out = [0u8; MSG_DROP_ITEM_SIZE];
        write_header(&mut out, MSG_DROP_ITEM_SIZE as u16, MSG_DROP_ITEM_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.sour_type);
        wr_i32(&mut out, 16, self.sour_pos);
        wr_i32(&mut out, 20, self.rotate);
        wr_u16(&mut out, 24, self.grid_x);
        wr_u16(&mut out, 26, self.grid_y);
        wr_u16(&mut out, 28, self.item_id);
        out
    }
}

/// Encodes `MSG_CNFDropItem` (`28B`: `SourType@12, SourPos@16, Rotate@20, GridX@24, GridY@26`).
#[must_use]
#[inline]
pub fn encode_cnf_drop_item(
    tick: u32,
    sour_type: i32,
    sour_pos: i32,
    rotate: i32,
    grid_x: u16,
    grid_y: u16,
) -> [u8; MSG_CNF_DROP_ITEM_SIZE] {
    let mut out = [0u8; MSG_CNF_DROP_ITEM_SIZE];
    write_header(
        &mut out,
        MSG_CNF_DROP_ITEM_SIZE as u16,
        MSG_CNF_DROP_ITEM_OPCODE,
        0,
        tick,
    );
    wr_i32(&mut out, 12, sour_type);
    wr_i32(&mut out, 16, sour_pos);
    wr_i32(&mut out, 20, rotate);
    wr_u16(&mut out, 24, grid_x);
    wr_u16(&mut out, 26, grid_y);
    out
}

/// Decoded `MSG_GetItem` (`28B`: `DestType@12, DestPos@16, ItemID@20, GridX@22, GridY@24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgGetItemWire {
    pub dest_type: i32,
    pub dest_pos: i32,
    pub item_id: u16,
    pub grid_x: u16,
    pub grid_y: u16,
}

impl MsgGetItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_GET_ITEM_SIZE {
            return None;
        }
        Some(Self {
            dest_type: rd_i32(raw, 12),
            dest_pos: rd_i32(raw, 16),
            item_id: rd_u16(raw, 20),
            grid_x: rd_u16(raw, 22),
            grid_y: rd_u16(raw, 24),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_GET_ITEM_SIZE] {
        let mut out = [0u8; MSG_GET_ITEM_SIZE];
        write_header(&mut out, MSG_GET_ITEM_SIZE as u16, MSG_GET_ITEM_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.dest_type);
        wr_i32(&mut out, 16, self.dest_pos);
        wr_u16(&mut out, 20, self.item_id);
        wr_u16(&mut out, 22, self.grid_x);
        wr_u16(&mut out, 24, self.grid_y);
        out
    }
}

/// Encodes `MSG_DecayItem` (`16B`: `ItemID@12`).
#[must_use]
#[inline]
pub fn encode_decay_item(id: i16, tick: u32, item_id: i32) -> [u8; MSG_DECAY_ITEM_SIZE] {
    let mut out = [0u8; MSG_DECAY_ITEM_SIZE];
    write_header(&mut out, MSG_DECAY_ITEM_SIZE as u16, MSG_DECAY_ITEM_OPCODE, id, tick);
    wr_i32(&mut out, 12, item_id);
    out
}

/// Encodes `MSG_CNFGetItem` (`28B`: `DestType@12, DestPos@16, Item@20..28`).
#[must_use]
#[inline]
pub fn encode_cnf_get_item(
    id: i16,
    tick: u32,
    dest_type: i32,
    dest_pos: i32,
    item: &Item,
) -> [u8; MSG_CNF_GET_ITEM_SIZE] {
    let mut out = [0u8; MSG_CNF_GET_ITEM_SIZE];
    write_header(
        &mut out,
        MSG_CNF_GET_ITEM_SIZE as u16,
        MSG_CNF_GET_ITEM_OPCODE,
        id,
        tick,
    );
    wr_i32(&mut out, 12, dest_type);
    wr_i32(&mut out, 16, dest_pos);
    encode_item(item, &mut out[20..20 + ITEM_SIZE]);
    out
}

/// Decoded `MSG_Buy` (`24B`: `TargetID@12, TargetCarryPos@14, MyCarryPos@16, Coin@20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgBuyWire {
    pub raw_size: u16,
    pub client_tick: u32,
    pub target_id: u16,
    pub target_carry_pos: i16,
    pub my_carry_pos: i16,
    pub coin: i32,
}

impl MsgBuyWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_BUY_SIZE {
            return None;
        }
        Some(Self {
            raw_size: rd_u16(raw, 0),
            client_tick: rd_u32(raw, 8),
            target_id: rd_u16(raw, 12),
            target_carry_pos: rd_i16(raw, 14),
            my_carry_pos: rd_i16(raw, 16),
            coin: rd_i32(raw, 20),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16) -> [u8; MSG_BUY_SIZE] {
        let mut out = [0u8; MSG_BUY_SIZE];
        write_header(&mut out, MSG_BUY_SIZE as u16, MSG_BUY_OPCODE, id, self.client_tick);
        wr_u16(&mut out, 12, self.target_id);
        wr_i16(&mut out, 14, self.target_carry_pos);
        wr_i16(&mut out, 16, self.my_carry_pos);
        wr_i32(&mut out, 20, self.coin);
        out
    }
}

/// Decoded `MSG_Sell` (`20B`: `TargetID@12, MyType@14, MyPos@16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSellWire {
    pub id: i16,
    pub client_tick: u32,
    pub target_id: u16,
    pub my_type: i16,
    pub my_pos: i16,
}

impl MsgSellWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_SELL_SIZE {
            return None;
        }
        Some(Self {
            id: rd_i16(raw, 6),
            client_tick: rd_u32(raw, 8),
            target_id: rd_u16(raw, 12),
            my_type: rd_i16(raw, 14),
            my_pos: rd_i16(raw, 16),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self) -> [u8; MSG_SELL_SIZE] {
        let mut out = [0u8; MSG_SELL_SIZE];
        write_header(
            &mut out,
            MSG_SELL_SIZE as u16,
            MSG_SELL_OPCODE,
            self.id,
            self.client_tick,
        );
        wr_u16(&mut out, 12, self.target_id);
        wr_i16(&mut out, 14, self.my_type);
        wr_i16(&mut out, 16, self.my_pos);
        out
    }
}
