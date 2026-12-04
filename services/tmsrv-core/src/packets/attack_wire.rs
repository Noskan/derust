//! Exact little-endian codecs for `MSG_AttackOne` (`72B`), `MSG_AttackTwo` (`80B`), and `MSG_Attack` (`168B`).

use crate::packets::client_packets::{rd_i16, rd_i32, rd_u16};
use crate::packets::{
    DamageEntry, MSG_ATTACK_ONE_SIZE, MSG_ATTACK_SIZE, STRUCT_DAM_SIZE, wr_i16, wr_i32, wr_i64, wr_u16,
};
use crate::tables::MAX_TARGET;

/// Serialized size of `MSG_AttackTwo` (`80` bytes).
pub const MSG_ATTACK_TWO_SIZE: usize = 80;
/// Opcode of `MSG_AttackTwo` (`158 | 0x0300`).
pub const MSG_ATTACK_TWO_OPCODE: i16 = 158 | 0x0300;
const HEADER_DAM_OFFSET: usize = 60;

/// Mutable decoded attack packet across `MSG_AttackOne` (`72B`), `MSG_AttackTwo` (`80B`), and `MSG_Attack` (`168B`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgAttackWire {
    pub raw_size: u16,
    pub msg_type: i16,
    pub id: i16,
    pub client_tick: u32,
    pub fake_exp: i32,
    pub req_mp: i32,
    pub current_exp: i64,
    pub rsv: i16,
    pub pos_x: u16,
    pub pos_y: u16,
    pub target_x: u16,
    pub target_y: u16,
    pub attacker_id: u16,
    pub progress: u16,
    pub motion: u8,
    pub flag_local: u8,
    pub double_critical: u8,
    pub skill_parm: u8,
    pub current_mp: i32,
    pub skill_index: i16,
    pub wire_len: usize,
    pub dam_slots: usize,
    pub dam: [DamageEntry; MAX_TARGET],
}

impl MsgAttackWire {
    /// Decodes a validated `MSG_AttackOne` (`72B+`), `MSG_AttackTwo` (`80B+`), or `MSG_Attack` (`168B+`) frame.
    #[must_use]
    #[inline]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_ATTACK_ONE_SIZE {
            return None;
        }
        let wire_len = raw.len().min(MSG_ATTACK_SIZE);
        let dam_slots = ((wire_len - HEADER_DAM_OFFSET) / STRUCT_DAM_SIZE).min(MAX_TARGET);
        let mut dam = [DamageEntry::default(); MAX_TARGET];
        for (i, slot) in dam.iter_mut().take(dam_slots).enumerate() {
            let base = HEADER_DAM_OFFSET + i * STRUCT_DAM_SIZE;
            slot.target_id = rd_u16(raw, base);
            slot.damage = rd_i32(raw, base + 4);
        }
        Some(Self {
            raw_size: rd_u16(raw, 0),
            msg_type: rd_i16(raw, 4),
            id: rd_i16(raw, 6),
            client_tick: u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]),
            fake_exp: rd_i32(raw, 12),
            req_mp: rd_i32(raw, 16),
            current_exp: i64::from_le_bytes([raw[24], raw[25], raw[26], raw[27], raw[28], raw[29], raw[30], raw[31]]),
            rsv: rd_i16(raw, 32),
            pos_x: rd_u16(raw, 34),
            pos_y: rd_u16(raw, 36),
            target_x: rd_u16(raw, 38),
            target_y: rd_u16(raw, 40),
            attacker_id: rd_u16(raw, 42),
            progress: rd_u16(raw, 44),
            motion: raw[46],
            flag_local: raw[47],
            double_critical: raw[48],
            skill_parm: raw[49],
            current_mp: rd_i32(raw, 52),
            skill_index: rd_i16(raw, 56),
            wire_len,
            dam_slots,
            dam,
        })
    }

    /// Returns logical target iteration limit matching C++ `sizeof` comparisons on `m->Size`.
    #[must_use]
    #[inline]
    pub fn max_iter_slots(&self) -> usize {
        let sz = self.raw_size as usize;
        if sz < MSG_ATTACK_ONE_SIZE {
            MAX_TARGET
        } else if sz < MSG_ATTACK_TWO_SIZE {
            1.min(self.dam_slots)
        } else if sz < MSG_ATTACK_SIZE {
            2.min(self.dam_slots)
        } else {
            MAX_TARGET.min(self.dam_slots)
        }
    }

    /// Writes mutated wire fields back onto a byte slice matching the incoming packet length.
    #[inline]
    pub fn write_back(&self, raw_in: &[u8], out: &mut [u8; MSG_ATTACK_SIZE]) -> usize {
        let len = self.wire_len.min(raw_in.len()).min(MSG_ATTACK_SIZE);
        out[..len].copy_from_slice(&raw_in[..len]);
        wr_i16(out, 4, self.msg_type);
        wr_i16(out, 6, self.id);
        out[8..12].copy_from_slice(&self.client_tick.to_le_bytes());
        wr_i32(out, 12, self.fake_exp);
        wr_i32(out, 16, self.req_mp);
        wr_i64(out, 24, self.current_exp);
        wr_u16(out, 44, self.progress);
        out[46] = self.motion;
        out[48] = self.double_critical;
        wr_i32(out, 52, self.current_mp);
        for (i, d) in self.dam.iter().take(self.dam_slots).enumerate() {
            let base = HEADER_DAM_OFFSET + i * STRUCT_DAM_SIZE;
            if base + STRUCT_DAM_SIZE <= len {
                wr_u16(out, base, d.target_id);
                wr_i32(out, base + 4, d.damage);
            }
        }
        len
    }
}
