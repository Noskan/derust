//! Length-checked little-endian wire codecs for Slice 17 crafting & combine handlers (`Basedef.h`).

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::types::Item;

use crate::packets::write_header;
use crate::tables::MAX_COMBINE;
use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};

/// Exact C++17 opcodes verified against `Basedef.h` & `ProtocolLayoutCheck.cpp`.
pub const MSG_COMBINE_ITEM_OPCODE: i16 = 166 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_COMPLETE_OPCODE: i16 = 167 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_AILYN_OPCODE: i16 = 181 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_AGATHA_OPCODE: i16 = 186 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_TINY_OPCODE: i16 = 192 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_LINDY_OPCODE: i16 = 195 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_SHANY_OPCODE: i16 = 196 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_ODIN_OPCODE: i16 = 210 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_EHRE_OPCODE: i16 = 211 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_EXTRACAO_OPCODE: i16 = 212 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_ALQUIMIA_OPCODE: i16 = 225 | FLAG_CLIENT2GAME;
pub const MSG_COMBINE_ITEM_ODIN2_OPCODE: i16 = 226 | FLAG_CLIENT2GAME;

/// Exact C++17 `MSG_CombineItem` size (`84B`: `Item[8]@12`, `InvenPos[8]@76`).
pub const MSG_COMBINE_ITEM_SIZE: usize = 84;

/// Decoded `MSG_CombineItem` (`84B`: `Item[8]@12`, `InvenPos[8]@76`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgCombineItemWire {
    pub items: [Item; MAX_COMBINE],
    pub inven_pos: [i8; MAX_COMBINE],
}

impl MsgCombineItemWire {
    /// Decodes a validated `MSG_CombineItem` packet, returning `None` if shorter than `84` bytes.
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_COMBINE_ITEM_SIZE {
            return None;
        }
        let mut items = [Item::empty(); MAX_COMBINE];
        let mut inven_pos = [0i8; MAX_COMBINE];
        for i in 0..MAX_COMBINE {
            let ioff = 12 + i * ITEM_SIZE;
            items[i] = decode_item(&raw[ioff..ioff + ITEM_SIZE]);
            inven_pos[i] = raw[76 + i] as i8;
        }
        Some(Self { items, inven_pos })
    }

    /// Encodes this combine request into an `84`-byte wire frame for header `(opcode, id, tick)`.
    #[must_use]
    #[inline]
    pub fn encode(&self, opcode: i16, id: i16, tick: u32) -> [u8; MSG_COMBINE_ITEM_SIZE] {
        let mut out = [0u8; MSG_COMBINE_ITEM_SIZE];
        write_header(&mut out, MSG_COMBINE_ITEM_SIZE as u16, opcode, id, tick);
        for i in 0..MAX_COMBINE {
            let ioff = 12 + i * ITEM_SIZE;
            encode_item(&self.items[i], &mut out[ioff..ioff + ITEM_SIZE]);
            out[76 + i] = self.inven_pos[i] as u8;
        }
        out
    }
}
