//! Exact wire codecs, opcodes, constants, and Language IDs for Slice 22 (`_MSG_UseItem` + `Refine` + `Scrolls`).

use crate::packets::client_packets::MSG_SET_SHORT_SKILL_SIZE;
use crate::packets::world_wire::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};
use crate::packets::{wr_i32, wr_u16, write_header};
use crate::tables::ESCENE_FIELD;
use crate::tables::client_message_tables::MSG_SET_SHORT_SKILL_OPCODE;
use crate::tables::db_message_tables::{FLAG_DB2GAME, FLAG_GAME2DB};

#[inline]
fn rd_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn rd_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn rd_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// Opcode for `_MSG_UseItem` (`115 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME = 0x0373`).
pub const MSG_USE_ITEM_OPCODE: i16 = 115 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
/// Wire size of `MSG_UseItem` (`36` bytes: `12B` header + `4 x i32` + `3 x u16` + `2B` pad).
pub const MSG_USE_ITEM_SIZE: usize = 36;
/// Opcode for `_MSG_SoundEffect` (`163 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME = 0x03A3`).
pub const MSG_SOUND_EFFECT_OPCODE: i16 = 163 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_GuildBoard` (`165 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME = 0x03A5`).
pub const MSG_GUILD_BOARD_OPCODE: i16 = 165 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_DBPutInCapsule` (`61 | FLAG_DB2GAME | FLAG_GAME2DB`).
pub const MSG_DB_PUT_IN_CAPSULE_OPCODE: i16 = 61 | FLAG_DB2GAME | FLAG_GAME2DB;
/// Opcode for `_MSG_StartTime` (`161 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`).
pub const MSG_START_TIME_OPCODE: i16 = 161 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;

/// Duration constant `AFFECT_1H` (`450` ticks).
pub const AFFECT_1H: i32 = 450;
/// Duration constant `AFFECT_1D` (`10800` ticks).
pub const AFFECT_1D: i32 = 10_800;

/// Canonical celestial refine table (`Basedef.cpp::g_pCelestialRate`).
pub const CELESTIAL_RATE: [i32; 15] = [100, 100, 100, 100, 100, 100, 100, 100, 70, 50, 40, 40, 40, 10, 5];

// `Language.h` IDs referenced by `_MSG_UseItem` and `UseItem_*` sub-handlers.
pub const NN_LEVEL_UP: i32 = 53;
pub const NN_YOUVE_DONE_IT_ALREADY: i32 = 71;
pub const NN_ONLY_TO_EQUIPS: i32 = 74;
pub const NN_CANT_REFINE_MORE: i32 = 75;
pub const NN_FAIL_TO_REFINE: i32 = 76;
pub const NN_FAIL_TO_LEVEL_UP: i32 = 77;
pub const NN_CANT_USE_THAT_HERE: i32 = 96;
pub const NN_ALREADY_LEARNED_IT: i32 = 109;
pub const NN_ONLY_VILLAGE: i32 = 172;
pub const NN_REFINE_SUCCESS: i32 = 176;
pub const NN_MY_KING_BLESS1: i32 = 178;
pub const NN_SET_WARP: i32 = 186;
pub const NN_CANT_WITH_ARMOR: i32 = 205;
pub const NN_ONLY_LEVEL1_ARMOR: i32 = 224;
pub const NN_PARTY_LEADER_ONLY: i32 = 229;
pub const NN_INCUBATED: i32 = 253;
pub const NN_CANT_UPGRADE_MORE: i32 = 254;
pub const NN_MOUNT_GROWTH: i32 = 255;
pub const NN_MOUNT_NOT_MATCH: i32 = 256;
pub const NN_INCU_WAIT_MORE: i32 = 261;
pub const NN_CANT_GET_MORE_THAN_2G: i32 = 273;
pub const SN_LEARN_SEPHERA: i32 = 274;
pub const NN_ONLY_WHEN_CASTLE_WAR: i32 = 279;
pub const NN_ONLY_SAME_KINGDOM: i32 = 282;
pub const NN_SOMEONE_IS_ON_QUEST: i32 = 295;
pub const NN_ONLY_AT_TOR_ALTER: i32 = 296;
pub const NN_LEVEL_LIMIT: i32 = 298;
pub const NN_LEVEL_LIMIT2: i32 = 340;
pub const NN_CANT_EAT_MORE: i32 = 345;
pub const NN_NIGHT_LIMITED: i32 = 349;
pub const DN_LEVEL_LIMIT: i32 = 373;
pub const NN_NEED_BEFORE_QUEST: i32 = 382;
pub const DN_PLAY_QUEST: i32 = 383;
pub const NN_CASH_CHARGE_OK: i32 = 404;
pub const NS_GETEXP: i32 = 473;
pub const NN_FAILURE: i32 = 476;
pub const NN_GOD2CHARONLY: i32 = 498;
pub const DN_SANCREQ: i32 = 520;
pub const NN_MAX_BAG: i32 = 531;
pub const DD_NIGHTMARE_TIME: i32 = 532;

/// Decoded `MSG_UseItem` (`36B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgUseItemWire {
    pub id: i16,
    pub sour_type: i32,
    pub sour_pos: i32,
    pub dest_type: i32,
    pub dest_pos: i32,
    pub grid_x: u16,
    pub grid_y: u16,
    pub item_id: u16,
}

impl MsgUseItemWire {
    /// Decodes a `36`-byte `_MSG_UseItem` packet, rejecting truncated slices.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_USE_ITEM_SIZE {
            return None;
        }
        Some(Self {
            id: rd_i16(raw, 6),
            sour_type: rd_i32(raw, 12),
            sour_pos: rd_i32(raw, 16),
            dest_type: rd_i32(raw, 20),
            dest_pos: rd_i32(raw, 24),
            grid_x: rd_u16(raw, 28),
            grid_y: rd_u16(raw, 30),
            item_id: rd_u16(raw, 32),
        })
    }

    /// Encodes `self` into a canonical `36`-byte `_MSG_UseItem` wire frame.
    #[must_use]
    pub fn encode(&self, tick: u32) -> [u8; MSG_USE_ITEM_SIZE] {
        let mut out = [0u8; MSG_USE_ITEM_SIZE];
        write_header(&mut out, MSG_USE_ITEM_SIZE as u16, MSG_USE_ITEM_OPCODE, self.id, tick);
        wr_i32(&mut out, 12, self.sour_type);
        wr_i32(&mut out, 16, self.sour_pos);
        wr_i32(&mut out, 20, self.dest_type);
        wr_i32(&mut out, 24, self.dest_pos);
        wr_u16(&mut out, 28, self.grid_x);
        wr_u16(&mut out, 30, self.grid_y);
        wr_u16(&mut out, 32, self.item_id);
        out
    }
}

/// Encodes `MSG_SetShortSkill` (`32B`, `ID = ESCENE_FIELD`) with `SkillBar1` + `SkillBar2` (`UseItem_Quests.cpp:952`).
#[must_use]
pub fn encode_set_short_skill(
    skill_bar1: &[u8; 4],
    skill_bar2: &[u8; 16],
    tick: u32,
) -> [u8; MSG_SET_SHORT_SKILL_SIZE] {
    let mut out = [0u8; MSG_SET_SHORT_SKILL_SIZE];
    write_header(
        &mut out,
        MSG_SET_SHORT_SKILL_SIZE as u16,
        MSG_SET_SHORT_SKILL_OPCODE,
        ESCENE_FIELD,
        tick,
    );
    out[12..16].copy_from_slice(skill_bar1);
    out[16..32].copy_from_slice(skill_bar2);
    out
}
