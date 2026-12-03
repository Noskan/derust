//! Length-checked little-endian wire packet codecs for Slice 15 item/bank/seal handlers (`Basedef.h`).

use crate::packets::client_packets::{MSG_STANDARDPARM_SIZE, rd_i16, rd_i32, rd_u16, rd_u32};
use crate::packets::{copy_cstr_prefix, wr_i16, wr_i32, wr_u16, write_header};
use crate::tables::NAME_LENGTH;
use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_DB2GAME, FLAG_GAME2CLIENT, FLAG_GAME2DB};
use crate::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;

/// Verified `Basedef.h` / `ProtocolLayoutCheck.cpp` wire opcodes.
pub const MSG_DB_CAPSULE_INFO_OPCODE: i16 = 60 | FLAG_DB2GAME | FLAG_GAME2DB;
pub const MSG_DB_OUT_CAPSULE_OPCODE: i16 = 62 | FLAG_DB2GAME | FLAG_GAME2DB;
pub const MSG_GET_ITEM_OPCODE: i16 = 112 | FLAG_CLIENT2GAME;
pub const MSG_CNF_GET_ITEM_OPCODE: i16 = 113 | FLAG_GAME2CLIENT;
pub const MSG_DROP_ITEM_OPCODE: i16 = 114 | FLAG_CLIENT2GAME;
pub const MSG_CNF_DROP_ITEM_OPCODE: i16 = 117 | FLAG_GAME2CLIENT;
pub const MSG_BUY_OPCODE: i16 = 121 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_SELL_OPCODE: i16 = 122 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_WITHDRAW_OPCODE: i16 = 135 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_DEPOSIT_OPCODE: i16 = 136 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_CLOSE_SHOP_OPCODE: i16 = 150 | FLAG_GAME2CLIENT;
pub const MSG_PUTOUT_SEAL_OPCODE: i16 = 204 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_CAPSULE_INFO_OPCODE: i16 = 205 | FLAG_CLIENT2GAME;
pub const MSG_DELETE_ITEM_OPCODE: i16 = 228 | FLAG_CLIENT2GAME;
pub const MSG_SPLIT_ITEM_OPCODE: i16 = 229 | FLAG_CLIENT2GAME;

/// Exact C++17 wire frame byte lengths (`legacy_tmsrv_slice15_bench --sizes`).
pub const MSG_DELETE_ITEM_SIZE: usize = 20;
pub const MSG_UPDATE_ITEM_SIZE: usize = 20;
pub const MSG_SPLIT_ITEM_SIZE: usize = 24;
pub const MSG_PUTOUT_SEAL_SIZE: usize = 52;
pub const MSG_DB_OUT_CAPSULE_SIZE: usize = 56;

/// Decodes and re-encodes `MSG_STANDARDPARM` (`16B`, `Parm@12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgStandardParmWire {
    pub msg_type: i16,
    pub id: i16,
    pub client_tick: u32,
    pub parm: i32,
}

impl MsgStandardParmWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_STANDARDPARM_SIZE {
            return None;
        }
        Some(Self {
            msg_type: rd_i16(raw, 4),
            id: rd_i16(raw, 6),
            client_tick: rd_u32(raw, 8),
            parm: rd_i32(raw, 12),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self) -> [u8; MSG_STANDARDPARM_SIZE] {
        let mut out = [0u8; MSG_STANDARDPARM_SIZE];
        write_header(
            &mut out,
            MSG_STANDARDPARM_SIZE as u16,
            self.msg_type,
            self.id,
            self.client_tick,
        );
        wr_i32(&mut out, 12, self.parm);
        out
    }
}

/// Decoded `MSG_DeleteItem` (`20B`: `Slot@12, sIndex@16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDeleteItemWire {
    pub slot: i32,
    pub item_index: i32,
}

impl MsgDeleteItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_DELETE_ITEM_SIZE {
            return None;
        }
        Some(Self {
            slot: rd_i32(raw, 12),
            item_index: rd_i32(raw, 16),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_DELETE_ITEM_SIZE] {
        let mut out = [0u8; MSG_DELETE_ITEM_SIZE];
        write_header(&mut out, MSG_DELETE_ITEM_SIZE as u16, MSG_DELETE_ITEM_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.slot);
        wr_i32(&mut out, 16, self.item_index);
        out
    }
}

/// Decoded `MSG_SplitItem` (`24B`: `Slot@12, sIndex@16, Num@20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSplitItemWire {
    pub slot: i32,
    pub item_index: i32,
    pub num: i32,
}

impl MsgSplitItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_SPLIT_ITEM_SIZE {
            return None;
        }
        Some(Self {
            slot: rd_i32(raw, 12),
            item_index: rd_i32(raw, 16),
            num: rd_i32(raw, 20),
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_SPLIT_ITEM_SIZE] {
        let mut out = [0u8; MSG_SPLIT_ITEM_SIZE];
        write_header(&mut out, MSG_SPLIT_ITEM_SIZE as u16, MSG_SPLIT_ITEM_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.slot);
        wr_i32(&mut out, 16, self.item_index);
        wr_i32(&mut out, 20, self.num);
        out
    }
}

/// Decoded `MSG_PutoutSeal` (`52B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgPutoutSealWire {
    pub sour_type: i32,
    pub sour_pos: i32,
    pub dest_type: i32,
    pub dest_pos: i32,
    pub grid_x: u16,
    pub grid_y: u16,
    pub warp_id: u16,
    pub mob_name: [u8; NAME_LENGTH],
}

impl MsgPutoutSealWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_PUTOUT_SEAL_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[34..34 + NAME_LENGTH]);
        Some(Self {
            sour_type: rd_i32(raw, 12),
            sour_pos: rd_i32(raw, 16),
            dest_type: rd_i32(raw, 20),
            dest_pos: rd_i32(raw, 24),
            grid_x: rd_u16(raw, 28),
            grid_y: rd_u16(raw, 30),
            warp_id: rd_u16(raw, 32),
            mob_name,
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self, id: i16, tick: u32) -> [u8; MSG_PUTOUT_SEAL_SIZE] {
        let mut out = [0u8; MSG_PUTOUT_SEAL_SIZE];
        write_header(&mut out, MSG_PUTOUT_SEAL_SIZE as u16, MSG_PUTOUT_SEAL_OPCODE, id, tick);
        wr_i32(&mut out, 12, self.sour_type);
        wr_i32(&mut out, 16, self.sour_pos);
        wr_i32(&mut out, 20, self.dest_type);
        wr_i32(&mut out, 24, self.dest_pos);
        wr_u16(&mut out, 28, self.grid_x);
        wr_u16(&mut out, 30, self.grid_y);
        wr_u16(&mut out, 32, self.warp_id);
        out[34..34 + NAME_LENGTH].copy_from_slice(&self.mob_name);
        out
    }
}

/// Encodes `MSG_DBOutCapsule` (`56B`: `Slot@12, SourType@16, ..., MobName@38..54`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDbOutCapsuleWire {
    pub slot: i32,
    pub sour_type: i32,
    pub sour_pos: i32,
    pub dest_type: i32,
    pub dest_pos: i32,
    pub grid_x: u16,
    pub grid_y: u16,
    pub warp_id: u16,
    pub mob_name: [u8; NAME_LENGTH],
}

impl MsgDbOutCapsuleWire {
    #[must_use]
    #[inline]
    pub fn encode(&self, conn: i16, tick: u32) -> [u8; MSG_DB_OUT_CAPSULE_SIZE] {
        let mut out = [0u8; MSG_DB_OUT_CAPSULE_SIZE];
        write_header(
            &mut out,
            MSG_DB_OUT_CAPSULE_SIZE as u16,
            MSG_DB_OUT_CAPSULE_OPCODE,
            conn,
            tick,
        );
        wr_i32(&mut out, 12, self.slot);
        wr_i32(&mut out, 16, self.sour_type);
        wr_i32(&mut out, 20, self.sour_pos);
        wr_i32(&mut out, 24, self.dest_type);
        wr_i32(&mut out, 28, self.dest_pos);
        wr_u16(&mut out, 32, self.grid_x);
        wr_u16(&mut out, 34, self.grid_y);
        wr_u16(&mut out, 36, self.warp_id);
        copy_cstr_prefix(&mut out[38..38 + 12], &self.mob_name);
        out
    }
}

/// Decoded `MSG_UpdateItem` (`20B`: `ItemID@12, State@16, Height@18, dummy@19`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgUpdateItemWire {
    pub id: i16,
    pub client_tick: u32,
    pub item_id: i32,
    pub state: i16,
    pub height: u8,
    pub dummy: u8,
}

impl MsgUpdateItemWire {
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_UPDATE_ITEM_SIZE {
            return None;
        }
        Some(Self {
            id: rd_i16(raw, 6),
            client_tick: rd_u32(raw, 8),
            item_id: rd_i32(raw, 12),
            state: rd_i16(raw, 16),
            height: raw[18],
            dummy: raw[19],
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self) -> [u8; MSG_UPDATE_ITEM_SIZE] {
        let mut out = [0u8; MSG_UPDATE_ITEM_SIZE];
        write_header(
            &mut out,
            MSG_UPDATE_ITEM_SIZE as u16,
            MSG_UPDATE_ITEM_OPCODE,
            self.id,
            self.client_tick,
        );
        wr_i32(&mut out, 12, self.item_id);
        wr_i16(&mut out, 16, self.state);
        out[18] = self.height;
        out[19] = self.dummy;
        out
    }
}
