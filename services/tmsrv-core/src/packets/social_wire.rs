//! Exact length-checked wire codecs and opcodes for Slice 18 (`handlers/social/*.cpp`).

use crate::packets::write_header;
pub use crate::tables::CHAT_LENGTH;
use crate::tables::NAME_LENGTH;

pub use crate::tables::db_message_tables::{MSG_GUILD_ALLY_OPCODE, MSG_WAR_OPCODE};
pub use crate::tables::world_event_tables::MSG_ACCEPT_PARTY_OPCODE;
pub use crate::tables::{MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_REQ_PARTY_OPCODE};

/// Opcode for `_MSG_ReqChallange` (`141 | FLAG_GAME2CLIENT`).
pub const MSG_REQ_CHALLANGE_OPCODE: i16 = 141 | 0x0100;
/// Opcode for `_MSG_Challange` (`142 | FLAG_CLIENT2GAME`).
pub const MSG_CHALLANGE_OPCODE: i16 = 142 | 0x0200;
/// Opcode for `_MSG_ChallangeConfirm` (`143 | FLAG_CLIENT2GAME`).
pub const MSG_CHALLANGE_CONFIRM_OPCODE: i16 = 143 | 0x0200;
/// Opcode for `_MSG_GuildDisable` (`164 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`).
pub const MSG_GUILD_DISABLE_OPCODE: i16 = 164 | 0x0300;
/// Opcode for `_MSG_InviteGuild` (`213 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`).
pub const MSG_INVITE_GUILD_OPCODE: i16 = 213 | 0x0300;

/// Serialized size of `MSG_STANDARDPARM` (`16B`).
pub const MSG_STANDARD_PARM_SIZE: usize = 16;
/// Serialized size of `MSG_STANDARDPARM2` / `MSG_GuildAlly` (`20B`).
pub const MSG_STANDARD_PARM2_SIZE: usize = 20;
/// Serialized size of `MSG_AcceptParty` (`32B`).
pub const MSG_ACCEPT_PARTY_SIZE: usize = 32;
/// Serialized size of `MSG_SendReqParty` (`44B`).
pub const MSG_SEND_REQ_PARTY_SIZE: usize = 44;
/// Serialized size of `MSG_MessageChat` (`140B`).
pub const MSG_MESSAGE_CHAT_SIZE: usize = 140;

#[inline]
fn rd_i16(raw: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([raw[off], raw[off + 1]])
}

#[inline]
fn rd_i32(raw: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]])
}

#[inline]
fn wr_i16(raw: &mut [u8], off: usize, v: i16) {
    raw[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i32(raw: &mut [u8], off: usize, v: i32) {
    raw[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Decoded `MSG_STANDARDPARM` (`16B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgStandardParmWire {
    pub id: i16,
    pub parm: i32,
}

impl MsgStandardParmWire {
    /// Decodes a `16`-byte `MSG_STANDARDPARM` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_STANDARD_PARM_SIZE {
            return None;
        }
        Some(Self {
            id: rd_i16(raw, 6),
            parm: rd_i32(raw, 12),
        })
    }

    /// Encodes `MSG_STANDARDPARM` (`16B`).
    #[must_use]
    pub fn encode(opcode: i16, id: i16, tick: u32, parm: i32) -> [u8; MSG_STANDARD_PARM_SIZE] {
        let mut out = [0u8; MSG_STANDARD_PARM_SIZE];
        write_header(&mut out, MSG_STANDARD_PARM_SIZE as u16, opcode, id, tick);
        wr_i32(&mut out, 12, parm);
        out
    }
}

/// Decoded `MSG_STANDARDPARM2` / `MSG_GuildAlly` (`20B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgStandardParm2Wire {
    pub id: i16,
    pub parm1: i32,
    pub parm2: i32,
}

impl MsgStandardParm2Wire {
    /// Decodes a `20`-byte `MSG_STANDARDPARM2` / `MSG_GuildAlly` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_STANDARD_PARM2_SIZE {
            return None;
        }
        Some(Self {
            id: rd_i16(raw, 6),
            parm1: rd_i32(raw, 12),
            parm2: rd_i32(raw, 16),
        })
    }

    /// Encodes `MSG_STANDARDPARM2` (`20B`).
    #[must_use]
    pub fn encode(opcode: i16, id: i16, tick: u32, parm1: i32, parm2: i32) -> [u8; MSG_STANDARD_PARM2_SIZE] {
        let mut out = [0u8; MSG_STANDARD_PARM2_SIZE];
        write_header(&mut out, MSG_STANDARD_PARM2_SIZE as u16, opcode, id, tick);
        wr_i32(&mut out, 12, parm1);
        wr_i32(&mut out, 16, parm2);
        out
    }
}

/// Decoded `MSG_AcceptParty` (`32B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgAcceptPartyWire {
    pub msg_type: i16,
    pub id: i16,
    pub leader_id: i16,
    pub mob_name: [u8; NAME_LENGTH],
}

impl MsgAcceptPartyWire {
    /// Decodes a `32`-byte `MSG_AcceptParty` packet (enforces `mob_name[15] = 0`).
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_ACCEPT_PARTY_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[14..30]);
        mob_name[NAME_LENGTH - 1] = 0;
        Some(Self {
            msg_type: rd_i16(raw, 4),
            id: rd_i16(raw, 6),
            leader_id: rd_i16(raw, 12),
            mob_name,
        })
    }
}

/// Decoded `MSG_SendReqParty` (`44B`: `Leader: STRUCT_PARTY@12..38`, `TargetID@40..44`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSendReqPartyWire {
    pub id: i16,
    pub party_id: i16,
    pub leader_name: [u8; NAME_LENGTH],
    pub target_id: i32,
}

impl MsgSendReqPartyWire {
    /// Decodes a `44`-byte `MSG_SendReqParty` packet.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_SEND_REQ_PARTY_SIZE {
            return None;
        }
        let mut leader_name = [0u8; NAME_LENGTH];
        leader_name.copy_from_slice(&raw[22..38]);
        leader_name[NAME_LENGTH - 1] = 0;
        Some(Self {
            id: rd_i16(raw, 6),
            party_id: rd_i16(raw, 20),
            leader_name,
            target_id: rd_i32(raw, 40),
        })
    }

    /// Encodes a `44`-byte `MSG_SendReqParty` wire frame (`Leader.PartyID@20`, `Leader.MobName@22`, `TargetID@40`).
    #[must_use]
    pub fn encode(
        opcode: i16,
        id: i16,
        tick: u32,
        party_id: i16,
        leader_name: &[u8],
        target_id: i32,
    ) -> [u8; MSG_SEND_REQ_PARTY_SIZE] {
        let mut out = [0u8; MSG_SEND_REQ_PARTY_SIZE];
        write_header(&mut out, MSG_SEND_REQ_PARTY_SIZE as u16, opcode, id, tick);
        wr_i16(&mut out, 20, party_id);
        let n = leader_name.len().min(NAME_LENGTH - 1);
        out[22..22 + n].copy_from_slice(&leader_name[..n]);
        wr_i32(&mut out, 40, target_id);
        out
    }
}

/// Decoded `MSG_MessageChat` (`140B`: `String[128]@12..140`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgMessageChatWire {
    pub id: i16,
    pub text: [u8; CHAT_LENGTH],
}

impl MsgMessageChatWire {
    /// Decodes a `140`-byte `MSG_MessageChat` packet and guarantees double NUL termination `[126..128] = 0`.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_MESSAGE_CHAT_SIZE {
            return None;
        }
        let mut text = [0u8; CHAT_LENGTH];
        text.copy_from_slice(&raw[12..12 + CHAT_LENGTH]);
        text[CHAT_LENGTH - 1] = 0;
        text[CHAT_LENGTH - 2] = 0;
        Some(Self {
            id: rd_i16(raw, 6),
            text,
        })
    }
}
