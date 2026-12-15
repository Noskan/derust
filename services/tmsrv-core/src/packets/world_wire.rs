//! Exact length-checked wire codecs and opcodes for Slice 20 (`handlers/world/*.cpp`).

use crate::packets::write_header;
pub use crate::tables::db_message_tables::{FLAG_CLIENT2GAME, FLAG_GAME2CLIENT};

/// Opcode for `_MSG_Quest` (`139 | FLAG_CLIENT2GAME = 0x028B`).
pub const MSG_QUEST_OPCODE: i16 = 139 | FLAG_CLIENT2GAME;

// Basedef.h MSG_Quest NPC modes (1..=35).
pub const NPC_GOLD_DRAGON: i32 = 1;
pub const NPC_AMU_MISTICO: i32 = 2;
pub const NPC_MESTREHAB: i32 = 3;
pub const NPC_EXPLOIT_LEADER: i32 = 4;
pub const NPC_ARZAN_DRAGON: i32 = 5;
pub const NPC_TREINADORNEWBIE1: i32 = 6;
pub const NPC_TREINADORNEWBIE2: i32 = 7;
pub const NPC_TREINADORNEWBIE3: i32 = 8;
pub const NPC_TREINADORNEWBIE4: i32 = 9;
pub const NPC_COMP_SEPHI: i32 = 10;
pub const NPC_CAPAVERDE_TELEPORT: i32 = 11;
pub const NPC_MOUNT_MASTER: i32 = 12;
pub const NPC_ZAKUM: i32 = 13;
pub const NPC_JEFFI: i32 = 14;
pub const NPC_SHAMA: i32 = 15;
pub const NPC_KING: i32 = 16;
pub const NPC_KINGDOM: i32 = 17;
pub const NPC_URNAMMU: i32 = 18;
pub const NPC_CAPAVERDE_TRADE: i32 = 19;
pub const NPC_QUEST_COVEIRO: i32 = 20;
pub const NPC_QUEST_JARDINEIRO: i32 = 21;
pub const NPC_QUEST_KAIZEN: i32 = 22;
pub const NPC_QUEST_HIDRA: i32 = 23;
pub const NPC_QUEST_ELFOS: i32 = 24;
pub const NPC_UXMAL: i32 = 25;
pub const NPC_MOLARGARGULA: i32 = 26;
pub const NPC_BLACKORACLE: i32 = 27;
pub const NPC_QUEST_CAPAREAL: i32 = 28;
pub const NPC_CARBUNCLE_WIND: i32 = 29;
pub const NPC_PERZEN: i32 = 30;
pub const NPC_KIBITA: i32 = 31;
pub const NPC_GODGOVERNMENT: i32 = 32;
pub const NPC_SOBREVIVENTE: i32 = 33;
pub const NPC_LIDER_APRENDIZ: i32 = 34;
pub const NPC_GUARDA_REAL_EVT1: i32 = 35;
pub const NPC_JULI_GELO_TO_AZRAN: i32 = 36;
pub const NPC_JULI_AZRAN_TO_GELO: i32 = 37;

// Language.h IDs used across Slice 20.
pub const NN_GET_WATCHING_TOWN_MISSION: i32 = 3;
pub const NN_QEST06_COMPLETE: i32 = 6;
pub const NN_MONSTER_ATTAKING_US_HELP: i32 = 69;
pub const NN_YOUVE_DONE_IT_ALREADY: i32 = 71;
pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_NOT_ENOUGH_MONEY: i32 = 113;
pub const NN_NEED_1000000_GOLD: i32 = 152;
pub const NN_HURRY_HELPING_THEM: i32 = 153;
pub const NN_PARTY_ONLY: i32 = 154;
pub const NN_NEED_PURE_DIVINE: i32 = 155;
pub const NN_INITIALIZE_SKILL: i32 = 156;
pub const NN_NEED_10_PARTICLE: i32 = 157;
pub const NN_PROCESSING_COMPLETE: i32 = 158;
pub const NN_DENY_WHISPER: i32 = 165;
pub const NN_NEED_5000000_GOLD: i32 = 166;
pub const NN_CANT_WHEN_AUTO_TRADE: i32 = 170;
pub const NN_BATTLE_IN_PROGRESS: i32 = 193;
pub const SD_ZAKUM_QUEST_BY_S_N: i32 = 222;
pub const NN_ZAKUM_QUEST_EMPTY: i32 = 223;
pub const NN_ONLY_BY_WATER_SCROLL: i32 = 228;
pub const NN_NEWBIE_QUEST_ALREADY1: i32 = 230;
pub const NN_NEWBIE_QUEST_CHEERUP1: i32 = 231;
pub const NN_NEWBIE_QUEST_COMPLETE1: i32 = 232;
pub const NN_NEWBIE_QUEST_REWARD1: i32 = 233;
pub const NN_NEWBIE_QUEST_ALREADY2: i32 = 234;
pub const NN_NEWBIE_QUEST_CHEERUP2: i32 = 235;
pub const NN_NEWBIE_QUEST_COMPLETE2: i32 = 236;
pub const NN_NEWBIE_QUEST_REWARD2: i32 = 237;
pub const NN_NEWBIE_QUEST_ALREADY3: i32 = 238;
pub const NN_NEWBIE_QUEST_CHEERUP3: i32 = 239;
pub const NN_NEWBIE_QUEST_COMPLETE3: i32 = 240;
pub const NN_NEWBIE_QUEST_REWARD3: i32 = 241;
pub const NN_NEWBIE_QUEST_ALREADY4: i32 = 242;
pub const NN_NEWBIE_QUEST_CHEERUP4: i32 = 243;
pub const NN_NEWBIE_QUEST_COMPLETE4: i32 = 244;
pub const NN_NEWBIE_QUEST_REWARD4: i32 = 245;
pub const NN_CURE_ANIMALS: i32 = 257;
pub const DS_S_CURE_PRICE_D: i32 = 258;
pub const NN_CURED: i32 = 259;
pub const NN_CURE_FAILED: i32 = 260;
pub const NN_LEVEL_LIMIT: i32 = 298;
pub const NN_LEVEL_LIMIT2: i32 = 340;
pub const DN_PLAY_QUEST: i32 = 383;
pub const NN_NO_HAVE_QUEST: i32 = 384;
pub const SN_WANTEQUIPITEM: i32 = 477;
pub const SN_BRINGITEM: i32 = 519;
pub const SN_NEEDCLASS: i32 = 524;

/// Wire size of `MSG_STANDARD` (`12` bytes).
pub const MSG_STANDARD_SIZE: usize = 12;
/// Wire size of `MSG_STANDARDPARM` (`16` bytes).
pub const MSG_STANDARD_PARM_SIZE: usize = 16;
/// Wire size of `MSG_STANDARDPARM2` (`20` bytes).
pub const MSG_STANDARD_PARM2_SIZE: usize = 20;

/// Opcode for `_MSG_ReqTeleport` (`144 | FLAG_CLIENT2GAME = 0x0290`).
pub const MSG_REQ_TELEPORT_OPCODE: i16 = 144 | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_ChangeCity` (`145 | FLAG_CLIENT2GAME = 0x0291`).
pub const MSG_CHANGE_CITY_OPCODE: i16 = 145 | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_NoViewMob` (`105 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME = 0x0369`).
pub const MSG_NO_VIEW_MOB_OPCODE: i16 = 105 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_ReqRanking` (`159 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME = 0x039F`).
pub const MSG_REQ_RANKING_OPCODE: i16 = 159 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;

/// Decoded `MSG_STANDARDPARM` (`16B`: `id`, `parm@12..16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgWorldParmWire {
    pub id: i16,
    pub parm: i32,
}

impl MsgWorldParmWire {
    /// Decodes a `16`-byte `MSG_STANDARDPARM` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_STANDARD_PARM_SIZE {
            return None;
        }
        Some(Self {
            id: i16::from_le_bytes([raw[6], raw[7]]),
            parm: i32::from_le_bytes(raw[12..16].try_into().ok()?),
        })
    }

    /// Encodes `self` into a canonical `16`-byte frame with `opcode` and `tick`.
    #[must_use]
    pub fn encode(&self, opcode: i16, tick: u32) -> [u8; MSG_STANDARD_PARM_SIZE] {
        let mut out = [0u8; MSG_STANDARD_PARM_SIZE];
        write_header(&mut out, MSG_STANDARD_PARM_SIZE as u16, opcode, self.id, tick);
        out[12..16].copy_from_slice(&self.parm.to_le_bytes());
        out
    }
}

/// Decoded `MSG_STANDARDPARM2` (`20B`: `id`, `parm1@12..16`, `parm2@16..20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgWorldParm2Wire {
    pub id: i16,
    pub parm1: i32,
    pub parm2: i32,
}

impl MsgWorldParm2Wire {
    /// Decodes a `20`-byte `MSG_STANDARDPARM2` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_STANDARD_PARM2_SIZE {
            return None;
        }
        Some(Self {
            id: i16::from_le_bytes([raw[6], raw[7]]),
            parm1: i32::from_le_bytes(raw[12..16].try_into().ok()?),
            parm2: i32::from_le_bytes(raw[16..20].try_into().ok()?),
        })
    }

    /// Encodes `self` into a canonical `20`-byte frame with `opcode` and `tick`.
    #[must_use]
    pub fn encode(&self, opcode: i16, tick: u32) -> [u8; MSG_STANDARD_PARM2_SIZE] {
        let mut out = [0u8; MSG_STANDARD_PARM2_SIZE];
        write_header(&mut out, MSG_STANDARD_PARM2_SIZE as u16, opcode, self.id, tick);
        out[12..16].copy_from_slice(&self.parm1.to_le_bytes());
        out[16..20].copy_from_slice(&self.parm2.to_le_bytes());
        out
    }
}
