//! Player snapshot, QoL packet DTOs, and wire encoders (`MSG_QolTeleport`, `MSG_QolLootFilter`).
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::qol_packets::{
//!     LootFilterPacket, PlayerSnapshot, build_teleport_packet, decode_loot_filter_packet,
//! };
//!
//! let p = PlayerSnapshot { char_id: 9, hp: 100, raw_level: 399, equip0_index: 7 };
//! assert!(p.is_alive());
//! assert!(p.is_evolved());
//! assert_eq!(p.display_level(), 400);
//!
//! let tp = build_teleport_packet(9, 28);
//! assert_eq!(tp.len(), 16);
//! assert_eq!(u16::from_le_bytes([tp[12], tp[13]]), 28);
//!
//! let mut raw = [0u8; 28];
//! raw[12] = 1;
//! raw[13] = 0x3F;
//! let pkt = decode_loot_filter_packet(&raw).unwrap();
//! assert_eq!(pkt.enabled, 1);
//! assert_eq!(pkt.grade_mask, 0x3F);
//! ```

use crate::qol_catalog::{
    LOOT_CAT_ALL, LOOT_GRADE_ALL, LOOT_QUALITY_ALL, MSG_QOL_LOOT_FILTER_OPCODE, MSG_QOL_TELEPORT_OPCODE,
};

/// Byte size of `MSG_QolTeleport` (`16` bytes).
pub const MSG_QOL_TELEPORT_BYTES: usize = 16;
/// Byte size of `MSG_QolLootFilter` (`28` bytes).
pub const MSG_QOL_LOOT_FILTER_BYTES: usize = 28;

/// Read-only snapshot of the player character needed by `QolHub` (`g_pObjectManager`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerSnapshot {
    /// Active character object ID (`m_dwCharID`).
    pub char_id: u32,
    /// Current HP (`CurrentScore.Hp`).
    pub hp: i32,
    /// Raw 0-based score level (`CurrentScore.Level`).
    pub raw_level: i32,
    /// Face item index in `Equip[0].sIndex` (`0..39` with `% 10 >= 6` = evolved).
    pub equip0_index: i16,
}

impl PlayerSnapshot {
    /// Returns `true` when `Equip[0].sIndex` indicates Arch/Celestial/Subcelestial (`QolHub::IsPlayerEvolved`).
    #[inline]
    pub const fn is_evolved(&self) -> bool {
        let face = self.equip0_index as i32;
        face >= 0 && face < 40 && (face % 10) >= 6
    }

    /// Returns 1-based display level (`QolHub::GetPlayerDisplayLevel`).
    #[inline]
    pub const fn display_level(&self) -> i32 {
        if self.raw_level >= 0 { self.raw_level + 1 } else { 1 }
    }

    /// Returns `true` when `CurrentScore.Hp > 0` (`QolHub::IsPlayerAlive`).
    #[inline]
    pub const fn is_alive(&self) -> bool {
        self.hp > 0
    }
}

/// Decoded payload of `MSG_QolLootFilter` (`28` bytes on wire).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LootFilterPacket {
    /// Non-zero when drop filter is active (`Enabled`).
    pub enabled: u8,
    /// Equipment grade bitmask (`GradeMask`).
    pub grade_mask: u8,
    /// Armor quality bitmask (`QualityMask`).
    pub quality_mask: u8,
    /// Sync flags (`0` = normal sync, `1` = reset stats).
    pub flags: u8,
    /// Category bitmask (`CategoryMask`).
    pub category_mask: u16,
    /// Filtered item count (`SoldCount`).
    pub sold_count: u32,
    /// Total gold earned (`GoldEarned`).
    pub gold_earned: u32,
}

/// Result of evaluating teleport eligibility (`QolHub::CanTeleportTo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeleportCheck {
    /// Whether the `"TELEPORTAR"` action is currently enabled.
    pub allowed: bool,
    /// Localized Portuguese status string.
    pub reason: String,
    /// Quantized cooldown progress (`0..=1000`, or `-1` when no cooldown bar is shown).
    pub cooldown_permille: i32,
}

/// Encodes a 16-byte `MSG_QolTeleport` request packet (`QolHub::SendTeleportToDest`).
#[inline]
pub fn build_teleport_packet(char_id: u32, dest_id: u16) -> [u8; MSG_QOL_TELEPORT_BYTES] {
    let mut out = [0u8; MSG_QOL_TELEPORT_BYTES];
    out[0..2].copy_from_slice(&(MSG_QOL_TELEPORT_BYTES as u16).to_le_bytes());
    out[4..6].copy_from_slice(&MSG_QOL_TELEPORT_OPCODE.to_le_bytes());
    out[6..8].copy_from_slice(&(char_id as u16).to_le_bytes());
    out[12..14].copy_from_slice(&dest_id.to_le_bytes());
    out
}

/// Encodes a 28-byte `MSG_QolLootFilter` sync packet (`QolHub::SendLootFilterSync`).
#[inline]
pub fn build_loot_filter_packet(
    char_id: u32,
    enabled: bool,
    category_mask: u16,
    grade_mask: u8,
    quality_mask: u8,
    flags: u8,
) -> Option<[u8; MSG_QOL_LOOT_FILTER_BYTES]> {
    if char_id == 0 {
        return None;
    }
    let mut out = [0u8; MSG_QOL_LOOT_FILTER_BYTES];
    out[0..2].copy_from_slice(&(MSG_QOL_LOOT_FILTER_BYTES as u16).to_le_bytes());
    out[4..6].copy_from_slice(&MSG_QOL_LOOT_FILTER_OPCODE.to_le_bytes());
    out[6..8].copy_from_slice(&(char_id as u16).to_le_bytes());
    out[12] = u8::from(enabled);
    out[13] = grade_mask & LOOT_GRADE_ALL;
    out[14] = quality_mask & LOOT_QUALITY_ALL;
    out[15] = flags;
    out[16..18].copy_from_slice(&(category_mask & LOOT_CAT_ALL).to_le_bytes());
    Some(out)
}

/// Decodes a 28-byte wire `MSG_QolLootFilter` slice (`ProtocolLayoutCheck.cpp:10-16`).
pub fn decode_loot_filter_packet(bytes: &[u8]) -> Option<LootFilterPacket> {
    if bytes.len() < MSG_QOL_LOOT_FILTER_BYTES {
        return None;
    }
    Some(LootFilterPacket {
        enabled: bytes[12],
        grade_mask: bytes[13],
        quality_mask: bytes[14],
        flags: bytes[15],
        category_mask: u16::from_le_bytes([bytes[16], bytes[17]]),
        sold_count: u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        gold_earned: u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
    })
}
