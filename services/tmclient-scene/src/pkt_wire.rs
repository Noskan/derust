//! Bounds-checked Server-to-Client (`S->C`) wire packet decoders for `MSG_Attack*`
//! (`0x367`, `0x39D`, `0x39E`), `MSG_Action` (`0x366`, `0x368`, `0x36C`), and
//! `MSG_CreateMob` / `MSG_CreateMobTrade` (`0x364`, `0x363`).
//!
//! Eliminates C++17 raw `reinterpret_cast<MSG_Attack*>` over-reads on `72`-byte
//! `MSG_AttackOne` and `80`-byte `MSG_AttackTwo` packets, fixes signed 32-bit integer
//! overflow in boss `BigHp` computation (`TMFieldScene_Packets.cpp:727`), and handles the
//! `Desc[24]` offset shift of `Server` (citizenship) in `MSG_CreateMobTrade`.
//!
//! # Examples
//!
//! ```
//! use tmclient_combat::packets::{AttackPacket, OPCODE_ATTACK_ONE};
//! use tmclient_scene::pkt_wire::{compute_boss_big_hp, decode_attack_wire};
//!
//! let mut out = AttackPacket::new(OPCODE_ATTACK_ONE, 100, 2100, 2105, -1);
//! out.dam[0].target_id = 1250;
//! out.dam[0].damage = 450;
//! let wire = out.to_wire_bytes(72);
//!
//! let decoded = decode_attack_wire(&wire).expect("valid 72-byte MSG_AttackOne");
//! assert_eq!(decoded.target_count, 1);
//! assert_eq!(decoded.dam[0].target_id, 1250);
//! assert_eq!(decoded.dam[1].target_id, 0); // never over-reads past 72 bytes
//!
//! // Item 1937 (+9 -> sanc_mult = 9000) * MaxHp 30_000 = 270_000_000 (no 32-bit overflow even at +12):
//! let (_, max_big) = compute_boss_big_hp((12u16 << 12) | 1937, 25_000, 30_000, false);
//! assert_eq!(max_big, 360_000_000);
//! ```

use tmclient_combat::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
use tmclient_common::item_sanc::get_sub_guild;

use crate::human_move::ActionMovePacket;

/// `MSG_CreateMobTrade_Opcode` (`0x363`).
pub const OPCODE_CREATE_MOB_TRADE: u16 = 0x363;
/// `MSG_CreateMob_Opcode` (`0x364`).
pub const OPCODE_CREATE_MOB: u16 = 0x364;

/// Bounds-validated incoming `MSG_Attack` / `MSG_AttackTwo` / `MSG_AttackOne` payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedAttackPacket {
    pub opcode: u16,
    pub header_id: u16,
    pub fake_exp: i32,
    pub req_mp: i32,
    pub current_exp: i64,
    pub pos_x: u16,
    pub pos_y: u16,
    pub target_x: u16,
    pub target_y: u16,
    pub attacker_id: u16,
    pub progress: u16,
    pub motion: i8,
    pub flag_local: i8,
    pub double_critical: i8,
    pub skill_parm: i8,
    pub current_mp: i32,
    pub skill_index: i16,
    pub target_count: usize,
    pub dam: [DamEntry; 13],
}

impl DecodedAttackPacket {
    /// Converts a logical [`AttackPacket`] into a [`DecodedAttackPacket`] for in-memory tests.
    #[must_use]
    pub const fn from_attack_packet(pkt: &AttackPacket) -> Self {
        let target_count = match pkt.opcode {
            OPCODE_ATTACK_ONE => 1,
            OPCODE_ATTACK_TWO => 2,
            _ => 13,
        };
        Self {
            opcode: pkt.opcode,
            header_id: pkt.header_id,
            fake_exp: 0,
            req_mp: 0,
            current_exp: 0,
            pos_x: pkt.pos_x,
            pos_y: pkt.pos_y,
            target_x: pkt.target_x,
            target_y: pkt.target_y,
            attacker_id: pkt.attacker_id,
            progress: pkt.progress,
            motion: pkt.motion,
            flag_local: pkt.flag_local,
            double_critical: pkt.double_critical,
            skill_parm: pkt.skill_parm,
            current_mp: pkt.current_mp,
            skill_index: pkt.skill_index,
            target_count,
            dam: pkt.dam,
        }
    }
}

/// Safely decodes a `72`-, `80`-, or `168`-byte `MSG_Attack*` wire buffer without reading past
/// the opcode's valid target array (`1`, `2`, or `13` `STRUCT_DAM` slots).
#[must_use]
pub fn decode_attack_wire(buf: &[u8]) -> Option<DecodedAttackPacket> {
    if buf.len() < 68 {
        return None;
    }
    let opcode = u16::from_le_bytes([buf[4], buf[5]]);
    let (target_count, min_len) = match opcode {
        OPCODE_ATTACK_ONE => (1usize, 68usize),
        OPCODE_ATTACK_TWO => (2usize, 76usize),
        OPCODE_ATTACK_MULTI => (13usize, 164usize),
        _ => return None,
    };
    if buf.len() < min_len {
        return None;
    }

    let header_id = u16::from_le_bytes([buf[6], buf[7]]);
    let fake_exp = i32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
    let req_mp = i32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let current_exp = i64::from_le_bytes([buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31]]);
    let pos_x = u16::from_le_bytes([buf[34], buf[35]]);
    let pos_y = u16::from_le_bytes([buf[36], buf[37]]);
    let target_x = u16::from_le_bytes([buf[38], buf[39]]);
    let target_y = u16::from_le_bytes([buf[40], buf[41]]);
    let attacker_id = u16::from_le_bytes([buf[42], buf[43]]);
    let progress = u16::from_le_bytes([buf[44], buf[45]]);
    let motion = buf[46] as i8;
    let flag_local = buf[47] as i8;
    let double_critical = buf[48] as i8;
    let skill_parm = buf[49] as i8;
    let current_mp = i32::from_le_bytes([buf[52], buf[53], buf[54], buf[55]]);
    let skill_index = i16::from_le_bytes([buf[56], buf[57]]);

    let mut dam = [DamEntry::default(); 13];
    for (i, slot) in dam.iter_mut().take(target_count).enumerate() {
        let off = 60 + i * 8;
        slot.target_id = u16::from_le_bytes([buf[off], buf[off + 1]]);
        slot.damage = i32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
    }

    Some(DecodedAttackPacket {
        opcode,
        header_id,
        fake_exp,
        req_mp,
        current_exp,
        pos_x,
        pos_y,
        target_x,
        target_y,
        attacker_id,
        progress,
        motion,
        flag_local,
        double_critical,
        skill_parm,
        current_mp,
        skill_index,
        target_count,
        dam,
    })
}

/// Safely decodes a `52`-byte `MSG_Action` (`0x366`, `0x368`, `0x36C`) wire slice.
#[must_use]
pub fn decode_action_wire(buf: &[u8]) -> Option<(u16, u16, ActionMovePacket)> {
    if buf.len() < 52 {
        return None;
    }
    let opcode = u16::from_le_bytes([buf[4], buf[5]]);
    let sender_id = u16::from_le_bytes([buf[6], buf[7]]);
    let pos_x = i32::from(i16::from_le_bytes([buf[12], buf[13]]));
    let pos_y = i32::from(i16::from_le_bytes([buf[14], buf[15]]));
    let effect = i32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let speed = i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
    let mut route = [0u8; 24];
    route.copy_from_slice(&buf[24..48]);
    let target_x = i32::from(i16::from_le_bytes([buf[48], buf[49]]));
    let target_y = i32::from(i16::from_le_bytes([buf[50], buf[51]]));

    Some((
        opcode,
        sender_id,
        ActionMovePacket {
            pos_x,
            pos_y,
            effect,
            speed,
            route,
            target_x,
            target_y,
        },
    ))
}

/// Computes boss `(m_BigHp, m_MaxBigHp)` (`TMFieldScene_Packets.cpp:710-737`).
///
/// Uses `i64` arithmetic before clamping to `2_000_000_000` in production mode
/// (`legacy_compat = false`), eliminating signed 32-bit integer overflow when
/// `equip13` is `1937` (`nSanc * 1000`).
#[inline]
#[must_use]
pub const fn compute_boss_big_hp(equip13: u16, score_hp: i16, score_max_hp: i16, legacy_compat: bool) -> (u32, u32) {
    let item_code = equip13 & 0xFFF;
    if item_code != 786 && item_code != 1936 && item_code != 1937 {
        return (0, 0);
    }
    let mut sanc = (equip13 >> 12) as i32;
    if sanc < 2 {
        sanc = 2;
    }
    if item_code == 1936 {
        sanc *= 10;
    } else if item_code == 1937 {
        sanc *= 1000;
    }

    if legacy_compat {
        let mut tmp_hp = (score_hp as i32).wrapping_mul(sanc);
        if tmp_hp > 2_000_000_000 {
            tmp_hp = 2_000_000_000;
        }
        let mut tmp_max = (score_max_hp as i32).wrapping_mul(sanc);
        if tmp_max > 2_000_000_000 {
            tmp_max = 2_000_000_000;
        }
        (tmp_hp as u32, tmp_max as u32)
    } else {
        let hp64 = if score_hp > 0 { score_hp as i64 } else { 0 };
        let max64 = if score_max_hp > 0 { score_max_hp as i64 } else { 0 };
        let raw_big = hp64 * (sanc as i64);
        let raw_max = max64 * (sanc as i64);
        let big_hp = if raw_big > 2_000_000_000 {
            2_000_000_000
        } else {
            raw_big
        } as u32;
        let max_big_hp = if raw_max > 2_000_000_000 {
            2_000_000_000
        } else {
            raw_max
        } as u32;
        (big_hp, max_big_hp)
    }
}

/// Applies the `MSG_CreateMobTrade` (`0x363`) mannequin transformation (`TMFieldScene_Packets.cpp:526-546`)
/// when `trade_desc` is non-empty.
pub fn apply_trade_mannequin_override(
    equip: &mut [u16; 16],
    equip2: &mut [u8; 16],
    affect: &mut [u16; 32],
    score_con: &mut i16,
    trade_desc: &[u8],
) -> bool {
    let has_desc = trade_desc.first().is_some_and(|&b| b != 0);
    if !has_desc {
        return false;
    }
    for i in 1..16 {
        equip[i] &= 0xFFF;
        equip2[i] = 0;
    }
    for slot in affect.iter_mut().skip(1) {
        *slot = 0;
    }
    equip[0] = 230;
    equip[6] = 0;
    equip[7] = 0;
    equip[14] = 0;
    *score_con = 15_000;
    true
}

/// Extracts name, kill counters, chaos level, and citizenship from `MSG_CreateMob` / `Trade`
/// (`TMFieldScene_Packets.cpp:556-582`).
#[must_use]
pub fn decode_create_mob_identity(
    mob_id: u16,
    raw_name: &[u8; 16],
    raw_nick: &[u8; 26],
    server_byte: i8,
) -> ([u8; 16], [u8; 26], i16, u16, u8, i16) {
    let mut name = *raw_name;
    let mut nick = *raw_nick;
    nick[25] = 0;
    if mob_id > 0 && mob_id < 1000 {
        let cur_kill = i16::from(name[13]);
        let total_kill = u16::from_le_bytes([name[14], name[15]]);
        let chaos = name[12];
        name[12] = 0;
        name[15] = 0;
        (name, nick, cur_kill, total_kill, chaos, i16::from(server_byte))
    } else {
        name[15] = 0;
        (name, nick, 0, 0, 75, 0)
    }
}

/// Resolves `(guild_id, sub_guild, channel, medal_icon_index)` (`TMFieldScene_Packets.cpp:634-676`).
#[inline]
#[must_use]
pub fn resolve_guild_mark_meta(us_guild: u16, guild_level: u8) -> Option<(i32, i32, i32, i16)> {
    if us_guild == 0 {
        return None;
    }
    let lv = i32::from(guild_level);
    let sub_guild = get_sub_guild(lv);
    let guild_id = i32::from(us_guild & 0xFFF);
    let channel = (i32::from(us_guild) >> 12) & 0xF;
    let medal = match guild_level {
        0 | 2 => 508,
        1 => 535,
        3 => 526,
        4 => 527,
        5 => 528,
        6 => 529,
        7 => 530,
        8 => 531,
        9 => 509,
        _ => 0,
    };
    Some((guild_id, sub_guild, channel, medal))
}

/// Maps `Merchant >> 4` numpad direction (`1..=9`) to initial yaw angle in radians
/// (`TMFieldScene_Packets.cpp:681-699`).
#[inline]
#[must_use]
pub const fn resolve_merchant_facing_radians(merchant_byte: u8) -> f32 {
    const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
    match merchant_byte >> 4 {
        6 => 180.0 * DEG_TO_RAD,
        9 => 135.0 * DEG_TO_RAD,
        8 => 90.0 * DEG_TO_RAD,
        7 => 45.0 * DEG_TO_RAD,
        4 => 0.0,
        1 => 315.0 * DEG_TO_RAD,
        2 => 270.0 * DEG_TO_RAD,
        3 => 225.0 * DEG_TO_RAD,
        _ => 0.0,
    }
}
