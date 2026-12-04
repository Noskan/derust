//! Outgoing `SendFunc` wire packet encoders (`Basedef.h` / `ProtocolLayoutCheck.cpp` exact).

#[path = "send_packets_state.rs"]
mod send_packets_state;

pub use send_packets_state::*;

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::{Item, Score};
use dbsrv_core::protocol::{ITEM_SIZE, SCORE_SIZE};

use crate::tables::{CHAT_LENGTH, MAX_AFFECT, MAX_EQUIP, MESSAGE_LENGTH};

use super::{copy_cstr_prefix, wr_i16, wr_i32, wr_i64, wr_u16, write_header};

pub const MSG_STANDARD_SIZE: usize = 12;
pub const MSG_STANDARD_PARM_SIZE: usize = 16;
pub const MSG_STANDARD_PARM2_SIZE: usize = 20;
pub const MSG_STANDARD_SHORT_PARM2_SIZE: usize = 16;
pub const MSG_STANDARD_PARM3_SIZE: usize = 24;
pub const MSG_MESSAGE_PANEL_SIZE: usize = 140;
pub const MSG_MESSAGE_BOX_OK_SIZE: usize = 116;
pub const MSG_MESSAGE_CHAT_SIZE: usize = 140;
pub const MSG_ENV_EFFECT_SIZE: usize = 24;
pub const MSG_MOTION_SIZE: usize = 20;
pub const MSG_SEND_ITEM_SIZE: usize = 24;
pub const MSG_UPDATE_EQUIP_SIZE: usize = 60;
pub const MSG_UPDATE_SCORE_SIZE: usize = 152;
pub const MSG_UPDATE_ETC_SIZE: usize = 48;
pub const MSG_CNF_MOB_KILL_SIZE: usize = 32;

#[inline]
pub(crate) fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn wr_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

/// Encodes `MSG_STANDARD` (`12B`).
#[must_use]
pub fn encode_standard(opcode: i16, id: i16, tick: u32) -> [u8; MSG_STANDARD_SIZE] {
    let mut out = [0u8; MSG_STANDARD_SIZE];
    write_header(&mut out, MSG_STANDARD_SIZE as u16, opcode, id, tick);
    out
}

/// Encodes `MSG_STANDARDPARM` / `MSG_RemoveMob` / `MSG_DecayItem` / `MSG_RemoveParty` (`16B`).
#[must_use]
pub fn encode_standard_parm(opcode: i16, id: i16, tick: u32, parm: i32) -> [u8; MSG_STANDARD_PARM_SIZE] {
    let mut out = [0u8; MSG_STANDARD_PARM_SIZE];
    write_header(&mut out, MSG_STANDARD_PARM_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, parm);
    out
}

/// Encodes `MSG_STANDARDPARM2` (`20B`).
#[must_use]
pub fn encode_standard_parm2(opcode: i16, id: i16, tick: u32, p1: i32, p2: i32) -> [u8; MSG_STANDARD_PARM2_SIZE] {
    let mut out = [0u8; MSG_STANDARD_PARM2_SIZE];
    write_header(&mut out, MSG_STANDARD_PARM2_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, p1);
    wr_i32(&mut out, 16, p2);
    out
}

/// Encodes `MSG_STANDARDSHORTPARM2` (`16B`).
#[must_use]
pub fn encode_standard_short_parm2(
    opcode: i16,
    id: i16,
    tick: u32,
    p1: i16,
    p2: i16,
) -> [u8; MSG_STANDARD_SHORT_PARM2_SIZE] {
    let mut out = [0u8; MSG_STANDARD_SHORT_PARM2_SIZE];
    write_header(&mut out, MSG_STANDARD_SHORT_PARM2_SIZE as u16, opcode, id, tick);
    wr_i16(&mut out, 12, p1);
    wr_i16(&mut out, 14, p2);
    out
}

/// Encodes `MSG_STANDARDPARM3` (`24B`).
#[must_use]
pub fn encode_standard_parm3(
    opcode: i16,
    id: i16,
    tick: u32,
    p1: i32,
    p2: i32,
    p3: i32,
) -> [u8; MSG_STANDARD_PARM3_SIZE] {
    let mut out = [0u8; MSG_STANDARD_PARM3_SIZE];
    write_header(&mut out, MSG_STANDARD_PARM3_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, p1);
    wr_i32(&mut out, 16, p2);
    wr_i32(&mut out, 20, p3);
    out
}

/// Encodes `MSG_MessagePanel` (`140B`).
#[must_use]
pub fn encode_message_panel(opcode: i16, id: i16, tick: u32, msg: &[u8]) -> [u8; MSG_MESSAGE_PANEL_SIZE] {
    let mut out = [0u8; MSG_MESSAGE_PANEL_SIZE];
    write_header(&mut out, MSG_MESSAGE_PANEL_SIZE as u16, opcode, id, tick);
    copy_cstr_prefix(&mut out[12..12 + MESSAGE_LENGTH - 2], msg);
    out
}

/// Encodes `MSG_MessageBoxOk` (`116B`).
#[must_use]
pub fn encode_message_box_ok(
    opcode: i16,
    id: i16,
    tick: u32,
    useless1: i32,
    useless2: i32,
    msg: &[u8],
) -> [u8; MSG_MESSAGE_BOX_OK_SIZE] {
    let mut out = [0u8; MSG_MESSAGE_BOX_OK_SIZE];
    write_header(&mut out, MSG_MESSAGE_BOX_OK_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, useless1);
    wr_i32(&mut out, 16, useless2);
    copy_cstr_prefix(&mut out[20..20 + MESSAGE_LENGTH - 1], msg);
    out
}

/// Encodes `MSG_MessageChat` (`140B`).
#[must_use]
pub fn encode_message_chat(opcode: i16, id: i16, tick: u32, msg: &[u8]) -> [u8; MSG_MESSAGE_CHAT_SIZE] {
    let mut out = [0u8; MSG_MESSAGE_CHAT_SIZE];
    write_header(&mut out, MSG_MESSAGE_CHAT_SIZE as u16, opcode, id, tick);
    copy_cstr_prefix(&mut out[12..12 + MESSAGE_LENGTH - 1], msg);
    let _ = CHAT_LENGTH;
    out
}

/// Encodes `MSG_EnvEffect` (`24B`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_env_effect(
    opcode: i16,
    id: i16,
    tick: u32,
    x1: i16,
    y1: i16,
    x2: i16,
    y2: i16,
    effect: i16,
    effect_parm: i16,
) -> [u8; MSG_ENV_EFFECT_SIZE] {
    let mut out = [0u8; MSG_ENV_EFFECT_SIZE];
    write_header(&mut out, MSG_ENV_EFFECT_SIZE as u16, opcode, id, tick);
    wr_i16(&mut out, 12, x1);
    wr_i16(&mut out, 14, y1);
    wr_i16(&mut out, 16, x2);
    wr_i16(&mut out, 18, y2);
    wr_i16(&mut out, 20, effect);
    wr_i16(&mut out, 22, effect_parm);
    out
}

/// Encodes `MSG_Motion` (`20B`).
#[must_use]
pub fn encode_motion(opcode: i16, id: i16, tick: u32, motion: i16, parm: i16, dir: i32) -> [u8; MSG_MOTION_SIZE] {
    let mut out = [0u8; MSG_MOTION_SIZE];
    write_header(&mut out, MSG_MOTION_SIZE as u16, opcode, id, tick);
    wr_i16(&mut out, 12, motion);
    wr_i16(&mut out, 14, parm);
    wr_i32(&mut out, 16, dir);
    out
}

/// Encodes `MSG_SendItem` (`24B`).
#[must_use]
pub fn encode_send_item(
    opcode: i16,
    id: i16,
    tick: u32,
    dest_type: i16,
    dest_pos: i16,
    item: &Item,
) -> [u8; MSG_SEND_ITEM_SIZE] {
    let mut out = [0u8; MSG_SEND_ITEM_SIZE];
    write_header(&mut out, MSG_SEND_ITEM_SIZE as u16, opcode, id, tick);
    wr_i16(&mut out, 12, dest_type);
    wr_i16(&mut out, 14, dest_pos);
    encode_item(item, &mut out[16..16 + ITEM_SIZE]);
    out
}

/// Encodes `MSG_UpdateEquip` (`60B`).
#[must_use]
pub fn encode_update_equip(
    opcode: i16,
    id: i16,
    tick: u32,
    equip: &[u16; MAX_EQUIP],
    equip2: &[u8; MAX_EQUIP],
) -> [u8; MSG_UPDATE_EQUIP_SIZE] {
    let mut out = [0u8; MSG_UPDATE_EQUIP_SIZE];
    write_header(&mut out, MSG_UPDATE_EQUIP_SIZE as u16, opcode, id, tick);
    for (i, &eq) in equip.iter().enumerate() {
        wr_u16(&mut out, 12 + i * 2, eq);
    }
    out[44..60].copy_from_slice(equip2);
    out
}

/// Inputs matching `MSG_UpdateScore` (`152B`).
pub struct UpdateScoreFields<'a> {
    pub score: &'a Score,
    pub critical: u8,
    pub save_mana: u8,
    pub affect: [u16; MAX_AFFECT],
    pub guild: u16,
    pub guild_level: u16,
    pub resist: [u8; 4],
    pub regen_hp: u8,
    pub regen_mp: u8,
    pub req_hp: i32,
    pub req_mp: i32,
    pub magic: u16,
    pub rsv: u16,
    pub learned_skill: u8,
}

/// Encodes `MSG_UpdateScore` (`152B`).
#[must_use]
pub fn encode_update_score(opcode: i16, id: i16, tick: u32, f: &UpdateScoreFields<'_>) -> [u8; MSG_UPDATE_SCORE_SIZE] {
    let mut out = [0u8; MSG_UPDATE_SCORE_SIZE];
    write_header(&mut out, MSG_UPDATE_SCORE_SIZE as u16, opcode, id, tick);
    encode_score(f.score, &mut out[12..12 + SCORE_SIZE]);
    out[60] = f.critical;
    out[61] = f.save_mana;
    for (i, &a) in f.affect.iter().enumerate() {
        wr_u16(&mut out, 62 + i * 2, a);
    }
    wr_u16(&mut out, 126, f.guild);
    wr_u16(&mut out, 128, f.guild_level);
    out[130..134].copy_from_slice(&f.resist);
    out[134] = f.regen_hp;
    out[135] = f.regen_mp;
    wr_i32(&mut out, 136, f.req_hp);
    wr_i32(&mut out, 140, f.req_mp);
    wr_u16(&mut out, 144, f.magic);
    wr_u16(&mut out, 146, f.rsv);
    out[148] = f.learned_skill;
    out
}

/// Encodes `MSG_UpdateEtc` (`48B`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_update_etc(
    opcode: i16,
    id: i16,
    tick: u32,
    fake_exp: u32,
    exp: i64,
    learned_skill: u64,
    score_bonus: u16,
    special_bonus: u16,
    skill_bonus: u16,
    magic: u16,
    coin: i32,
) -> [u8; MSG_UPDATE_ETC_SIZE] {
    let mut out = [0u8; MSG_UPDATE_ETC_SIZE];
    write_header(&mut out, MSG_UPDATE_ETC_SIZE as u16, opcode, id, tick);
    wr_u32(&mut out, 12, fake_exp);
    wr_i64(&mut out, 16, exp);
    wr_u64(&mut out, 24, learned_skill);
    wr_u16(&mut out, 32, score_bonus);
    wr_u16(&mut out, 34, special_bonus);
    wr_u16(&mut out, 36, skill_bonus);
    wr_u16(&mut out, 38, magic);
    wr_i32(&mut out, 40, coin);
    out
}

/// Encodes `MSG_CNFMobKill` (`32B`).
#[must_use]
pub fn encode_cnf_mob_kill(
    opcode: i16,
    id: i16,
    tick: u32,
    fake_exp: i32,
    killed_mob: u16,
    killer: u16,
    exp: i64,
) -> [u8; MSG_CNF_MOB_KILL_SIZE] {
    let mut out = [0u8; MSG_CNF_MOB_KILL_SIZE];
    write_header(&mut out, MSG_CNF_MOB_KILL_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, fake_exp);
    wr_u16(&mut out, 16, killed_mob);
    wr_u16(&mut out, 18, killer);
    wr_i64(&mut out, 24, exp);
    out
}
