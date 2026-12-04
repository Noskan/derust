//! Length-checked wire packet codecs for Slice 13 client messages (`Basedef.h`).

use crate::packets::{wr_i16, wr_i32, write_header};
use crate::tables::{MAX_ROUTE, NAME_LENGTH};

/// Exact wire sizes verified against C++ `--sizes`.
pub const MSG_STANDARD_SIZE: usize = 12;
pub const MSG_STANDARDPARM_SIZE: usize = 16;
pub const MSG_ACCOUNT_LOGIN_SIZE: usize = 120;
pub const MSG_CHARACTER_LOGIN_SIZE: usize = 36;
pub const MSG_CREATE_CHARACTER_SIZE: usize = 36;
pub const MSG_DELETE_CHARACTER_SIZE: usize = 48;
pub const MSG_ACCOUNT_SECURE_SIZE: usize = 32;
pub const MSG_REQ_TRANSPER_SIZE: usize = 52;
pub const MSG_MESSAGE_LOG_SIZE: usize = 140;
pub const MSG_MOTION_SIZE: usize = 20;
pub const MSG_APPLY_BONUS_SIZE: usize = 20;
pub const MSG_SET_SHORT_SKILL_SIZE: usize = 32;

/// Decoded 12-byte `HEADER` prefix (`MSG_STANDARD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub size: u16,
    pub key_word: u8,
    pub check_sum: u8,
    pub msg_type: i16,
    pub id: i16,
    pub client_tick: u32,
}

#[inline]
pub(crate) fn rd_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
pub(crate) fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
pub(crate) fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
pub(crate) fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodes a 12-byte wire header (`None` if `raw.len() < 12`).
#[must_use]
#[inline]
pub fn decode_header(raw: &[u8]) -> Option<PacketHeader> {
    if raw.len() < MSG_STANDARD_SIZE {
        return None;
    }
    Some(PacketHeader {
        size: rd_u16(raw, 0),
        key_word: raw[2],
        check_sum: raw[3],
        msg_type: rd_i16(raw, 4),
        id: rd_i16(raw, 6),
        client_tick: rd_u32(raw, 8),
    })
}

/// Rewrites only `Type` and `ID` on a copied frame buffer while keeping tail/padding intact.
pub fn rewrite_type_and_id(buf: &mut [u8], msg_type: i16, id: i16) {
    if buf.len() >= MSG_STANDARD_SIZE {
        wr_i16(buf, 4, msg_type);
        wr_i16(buf, 6, id);
    }
}

/// Decoded `_MSG_AccountLogin` (`120B`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgAccountLogin {
    pub version: i32,
    pub force: i32,
    pub mac: [i32; 4],
    pub account_name: [u8; 16],
}

impl MsgAccountLogin {
    /// Decodes a `120`-byte `MSG_AccountLogin` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_ACCOUNT_LOGIN_SIZE {
            return None;
        }
        let mut account_name = [0u8; 16];
        account_name.copy_from_slice(&raw[28..44]);
        let mac = [rd_i32(raw, 104), rd_i32(raw, 108), rd_i32(raw, 112), rd_i32(raw, 116)];
        Some(Self {
            version: rd_i32(raw, 96),
            force: rd_i32(raw, 100),
            mac,
            account_name,
        })
    }

    /// Encodes a fresh `120`-byte login request frame.
    #[must_use]
    pub fn encode(&self, msg_type: i16, id: i16, tick: u32) -> [u8; MSG_ACCOUNT_LOGIN_SIZE] {
        let mut out = [0u8; MSG_ACCOUNT_LOGIN_SIZE];
        write_header(&mut out, MSG_ACCOUNT_LOGIN_SIZE as u16, msg_type, id, tick);
        out[28..44].copy_from_slice(&self.account_name);
        wr_i32(&mut out, 96, self.version);
        wr_i32(&mut out, 100, self.force);
        for (i, &m) in self.mac.iter().enumerate() {
            wr_i32(&mut out, 104 + i * 4, m);
        }
        out
    }
}

/// Decoded `_MSG_CharacterLogin` (`36B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgCharacterLogin {
    pub slot: i32,
    pub force: i32,
}

impl MsgCharacterLogin {
    /// Decodes a `36`-byte `MSG_CharacterLogin` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_CHARACTER_LOGIN_SIZE {
            return None;
        }
        Some(Self {
            slot: rd_i32(raw, 12),
            force: rd_i32(raw, 16),
        })
    }
}

/// Decoded `_MSG_CreateCharacter` (`36B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgCreateCharacter {
    pub slot: i32,
    pub mob_name: [u8; NAME_LENGTH],
    pub mob_class: i32,
}

impl MsgCreateCharacter {
    /// Decodes a `36`-byte `MSG_CreateCharacter` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_CREATE_CHARACTER_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[16..32]);
        Some(Self {
            slot: rd_i32(raw, 12),
            mob_name,
            mob_class: rd_i32(raw, 32),
        })
    }
}

/// Decoded `_MSG_DeleteCharacter` (`48B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDeleteCharacter {
    pub slot: i32,
    pub mob_name: [u8; NAME_LENGTH],
}

impl MsgDeleteCharacter {
    /// Decodes a `48`-byte `MSG_DeleteCharacter` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_DELETE_CHARACTER_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[16..32]);
        Some(Self {
            slot: rd_i32(raw, 12),
            mob_name,
        })
    }
}

/// Decoded `_MSG_ReqTransper` (`52B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgReqTransper {
    pub result: i32,
    pub slot: i32,
    pub old_name: [u8; NAME_LENGTH],
    pub new_name: [u8; NAME_LENGTH],
}

impl MsgReqTransper {
    /// Decodes a `52`-byte `MSG_ReqTransper` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_REQ_TRANSPER_SIZE {
            return None;
        }
        let mut old_name = [0u8; NAME_LENGTH];
        let mut new_name = [0u8; NAME_LENGTH];
        old_name.copy_from_slice(&raw[20..36]);
        new_name.copy_from_slice(&raw[36..52]);
        Some(Self {
            result: rd_i32(raw, 12),
            slot: rd_i32(raw, 16),
            old_name,
            new_name,
        })
    }
}

/// Decoded `_MSG_Action` (`52B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgActionWire {
    pub msg_type: i16,
    pub client_tick: u32,
    pub pos_x: i16,
    pub pos_y: i16,
    pub effect: i32,
    pub speed: i32,
    pub route: [u8; MAX_ROUTE],
    pub target_x: i16,
    pub target_y: i16,
}

impl MsgActionWire {
    /// Decodes a `52`-byte `MSG_Action` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < 52 {
            return None;
        }
        let mut route = [0u8; MAX_ROUTE];
        route.copy_from_slice(&raw[24..48]);
        Some(Self {
            msg_type: rd_i16(raw, 4),
            client_tick: rd_u32(raw, 8),
            pos_x: rd_i16(raw, 12),
            pos_y: rd_i16(raw, 14),
            effect: rd_i32(raw, 16),
            speed: rd_i32(raw, 20),
            route,
            target_x: rd_i16(raw, 48),
            target_y: rd_i16(raw, 50),
        })
    }

    /// Writes mutated `ID`, coordinates, `Speed`, and `Route` onto a 52-byte buffer.
    pub fn write_into(&self, dst: &mut [u8; 52], id: i16) {
        wr_i16(dst, 6, id);
        wr_i16(dst, 12, self.pos_x);
        wr_i16(dst, 14, self.pos_y);
        wr_i32(dst, 16, self.effect);
        wr_i32(dst, 20, self.speed);
        dst[24..48].copy_from_slice(&self.route);
        wr_i16(dst, 48, self.target_x);
        wr_i16(dst, 50, self.target_y);
    }
}

/// Decoded `_MSG_ApplyBonus` (`20B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgApplyBonus {
    pub bonus_type: i16,
    pub detail: i16,
    pub target_id: u16,
}

impl MsgApplyBonus {
    /// Decodes a `20`-byte `MSG_ApplyBonus` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_APPLY_BONUS_SIZE {
            return None;
        }
        Some(Self {
            bonus_type: rd_i16(raw, 12),
            detail: rd_i16(raw, 14),
            target_id: rd_u16(raw, 16),
        })
    }
}

/// Decoded `_MSG_Motion` (`20B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgMotionWire {
    pub motion: i16,
    pub parm: i16,
    pub direction: i32,
}

impl MsgMotionWire {
    /// Decodes a `20`-byte `MSG_Motion` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_MOTION_SIZE {
            return None;
        }
        Some(Self {
            motion: rd_i16(raw, 12),
            parm: rd_i16(raw, 14),
            direction: rd_i32(raw, 16),
        })
    }
}

/// Decoded `_MSG_SetShortSkill` (`32B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgSetShortSkill {
    pub skill: [u8; 20],
}

impl MsgSetShortSkill {
    /// Decodes a `32`-byte `MSG_SetShortSkill` wire frame.
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_SET_SHORT_SKILL_SIZE {
            return None;
        }
        let mut skill = [0u8; 20];
        skill.copy_from_slice(&raw[12..32]);
        Some(Self { skill })
    }
}
