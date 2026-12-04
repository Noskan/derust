//! Exact length-checked wire codecs, opcodes, and constants for Slice 21 (`Quest_Kingdom` + `Quest_Special`).

use dbsrv_core::protocol::NAME_LENGTH;
use dbsrv_core::protocol::types::Item;

use crate::packets::world_wire::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};
use crate::packets::{copy_cstr_prefix, wr_i32, write_header};
use crate::tables::db_message_tables::FLAG_GAME2DB;
pub use crate::tables::item_spawn_tables::NN_TREASURE_MAP;

/// Wire size of `MSG_DBCreateArchCharacter` (`40B`).
pub const MSG_DB_CREATE_ARCH_SIZE: usize = 40;
/// Duration constant for 1-hour buff affects (`Basedef.h::AFFECT_1H`).
pub const AFFECT_1H: i32 = 450;

/// Opcode for `_MSG_DBUpdateSapphire` (`10 | FLAG_GAME2DB = 0x080A`).
pub const MSG_DB_UPDATE_SAPPHIRE_OPCODE: i16 = 10 | FLAG_GAME2DB;
/// Opcode for `_MSG_DBCreateArchCharacter` (`31 | FLAG_GAME2DB = 0x081F`).
pub const MSG_DB_CREATE_ARCH_OPCODE: i16 = 31 | FLAG_GAME2DB;
/// Opcode for `_MSG_SetClan` (`147 | FLAG_GAME2CLIENT = 0x0193`).
pub const MSG_SET_CLAN_OPCODE: i16 = 147 | FLAG_GAME2CLIENT;
/// Unused mask suppression; also check `_MSG_SendArchEffect` from `db_message_tables`.
pub const _CLIENT2GAME_KEEP: i16 = FLAG_CLIENT2GAME;

// Language.h IDs for Quest_Kingdom + Quest_Special.
pub const NN_WATCHING_TOWN_AWARDED: i32 = 5;
pub const SN_I_WWILL_ENCHANT_YOUR_WEAPON: i32 = 61;
pub const NN_GATHER_7_CLISTALS: i32 = 62;
pub const NN_EQUIP_WEAPON_TO_ENCHANT: i32 = 63;
pub const NN_ONLY_NOMAL_WEAPONS: i32 = 64;
pub const SN_NOW_I_WILL_ENCHANT_YOUR: i32 = 65;
pub const SN_ALL_VILLAGERS_THANKS_YOUR: i32 = 66;
pub const NN_GIVE_YOU_SOME_REWARD: i32 = 67;
pub const NN_GUARD_THIS_VILLAGE: i32 = 68;
pub const DN_NEED_D_SAPPHIRE: i32 = 177;
pub const NN_MY_KING_BLESS1: i32 = 178;
pub const NN_MY_KING_BLESS2: i32 = 179;
pub const NN_NEED_LEVEL: i32 = 180;
pub const DN_NEED_D_SAPPHIRE2: i32 = 189;
pub const NN_LEAVING_KINGDOM: i32 = 199;
pub const NN_NEXT_CHANCE: i32 = 200;
pub const NN_CONGRATULATIONS: i32 = 201;
pub const NN_STAT_INITIALIZED: i32 = 202;
pub const DN_WANT_STAT_INIT: i32 = 203;
pub const NN_CANT_WITH_ARMOR: i32 = 205;
pub const NN_PARTY_LEADER_ONLY: i32 = 229;
pub const NN_TICKET_USED: i32 = 268;
pub const NN_NEED_5_MATERIALS: i32 = 291;
pub const NN_SNOWIMP_CREATE_SUCCESS: i32 = 292;
pub const NN_SNOWIMP_NEED_2MGOLD: i32 = 293;
pub const NN_SET_SOUL: i32 = 302;
pub const NN_SOUL_MERGED: i32 = 303;
pub const NN_SEPHEROT_CREATED: i32 = 305;
pub const NN_SOUL_N_8_SEPHERA: i32 = 309;
pub const NN_NEED_8_SEPHERA: i32 = 311;
pub const NN_NIGHT_LIMITED: i32 = 349;
pub const NN_NIGHT_ALREADY: i32 = 350;
pub const NN_NOT_EQUIP_SATURDAY: i32 = 390;
pub const DN_CHANGE_COUNT: i32 = 420;
pub const DD_JOINTOWNPEP: i32 = 427;
pub const SN_ITEM_ARRIVED: i32 = 478;
pub const NN_MOREKILLPOINT: i32 = 499;
pub const DN_TOWN_SOUL_BUFF: i32 = 516;
pub const DN_TOWN_SOUL_NOBUFF: i32 = 517;
pub const DN_TOWN_SORRY: i32 = 518;
pub const DN_NEEDFAME: i32 = 523;
pub const SN_CARBUNCLEMSG: i32 = 534;

/// Treasure exchange definition (`shared/protocol/GameStructs.h::STRUCT_TREASURE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreasureEntry {
    pub source: i16,
    pub target: [Item; 5],
    pub rate: [i16; 5],
}

/// Decoded `MSG_DBCreateArchCharacter` (`40B`: `12B` header + `16B` name + `3 x i32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDbCreateArchWire {
    pub id: i16,
    pub mob_name: [u8; NAME_LENGTH],
    pub mob_class: i32,
    pub mortal_face: i32,
    pub mortal_slot: i32,
}

impl MsgDbCreateArchWire {
    /// Decodes a `40`-byte `MSG_DBCreateArchCharacter` frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_DB_CREATE_ARCH_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[12..28]);
        Some(Self {
            id: i16::from_le_bytes([raw[6], raw[7]]),
            mob_name,
            mob_class: i32::from_le_bytes(raw[28..32].try_into().ok()?),
            mortal_face: i32::from_le_bytes(raw[32..36].try_into().ok()?),
            mortal_slot: i32::from_le_bytes(raw[36..40].try_into().ok()?),
        })
    }

    /// Encodes `self` into a canonical `40`-byte frame with zeroed NUL-padded name.
    #[must_use]
    pub fn encode(&self, tick: u32) -> [u8; MSG_DB_CREATE_ARCH_SIZE] {
        let mut out = [0u8; MSG_DB_CREATE_ARCH_SIZE];
        write_header(
            &mut out,
            MSG_DB_CREATE_ARCH_SIZE as u16,
            MSG_DB_CREATE_ARCH_OPCODE,
            self.id,
            tick,
        );
        copy_cstr_prefix(&mut out[12..28], &self.mob_name);
        wr_i32(&mut out, 28, self.mob_class);
        wr_i32(&mut out, 32, self.mortal_face);
        wr_i32(&mut out, 36, self.mortal_slot);
        out
    }
}
