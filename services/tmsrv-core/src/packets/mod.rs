//! Exact client-matched WYD wire packet encoders (`ProtocolLayoutCheck.cpp` verified).

pub mod attack;
pub mod attack_wire;
pub mod builders;
pub mod client_packets;
pub mod combine_wire;
pub mod db_login_packets;
pub mod db_packets;
pub mod item_shop_wire;
pub mod item_wire;
pub mod quest_wire;
pub mod send_packets;
pub mod social_wire;
pub mod trade_wire;
pub mod use_item_wire;
pub mod whisper_wire;
pub mod world_wire;

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::{Item, Score};
use dbsrv_core::protocol::{ITEM_SIZE, SCORE_SIZE};

use crate::tables::{MAX_AFFECT, MAX_AUTOTRADETITLE, MAX_EQUIP, MAX_ROUTE, MAX_TARGET, NAME_LENGTH};

/// Serialized size of `MSG_CreateItem` (`32` bytes).
pub const MSG_CREATE_ITEM_SIZE: usize = 32;
/// Serialized size of `MSG_Action` (`52` bytes).
pub const MSG_ACTION_SIZE: usize = 52;
/// Serialized size of `MSG_CreateMob` (`232` bytes).
pub const MSG_CREATE_MOB_SIZE: usize = 232;
/// Serialized size of `MSG_CreateMobTrade` (`256` bytes).
pub const MSG_CREATE_MOB_TRADE_SIZE: usize = 256;
/// Serialized size of `STRUCT_DAM` (`8` bytes).
pub const STRUCT_DAM_SIZE: usize = 8;
/// Serialized size of `MSG_AttackOne` (`72` bytes).
pub const MSG_ATTACK_ONE_SIZE: usize = 72;
/// Serialized size of `MSG_Attack` (`168` bytes).
pub const MSG_ATTACK_SIZE: usize = 168;

/// Writes the 12-byte `HEADER` prefix in little-endian wire layout.
#[inline]
pub fn write_header(buf: &mut [u8], size: u16, msg_type: i16, id: i16, client_tick: u32) {
    buf[0..2].copy_from_slice(&size.to_le_bytes());
    buf[2] = 0;
    buf[3] = 0;
    buf[4..6].copy_from_slice(&msg_type.to_le_bytes());
    buf[6..8].copy_from_slice(&id.to_le_bytes());
    buf[8..12].copy_from_slice(&client_tick.to_le_bytes());
}

#[inline]
pub(crate) fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn wr_i64(b: &mut [u8], off: usize, v: i64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

/// Copies a C string slice up to NUL or `dst.len()`.
#[inline]
pub(crate) fn copy_cstr_prefix(dst: &mut [u8], src: &[u8]) {
    let end = src.iter().position(|&b| b == 0).unwrap_or(src.len()).min(dst.len());
    dst[..end].copy_from_slice(&src[..end]);
}

/// 8-byte damage entry (`STRUCT_DAM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageEntry {
    pub target_id: u16,
    pub damage: i32,
}

/// 32-byte ground-item creation packet (`MSG_CreateItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MsgCreateItem {
    pub id: i16,
    pub client_tick: u32,
    pub grid_x: u16,
    pub grid_y: u16,
    pub item_id: u16,
    pub item: Item,
    pub rotate: u8,
    pub state: u8,
    pub height: u8,
    pub create: u8,
    pub owner: u16,
}

impl MsgCreateItem {
    /// Encodes into canonical 32-byte wire frame.
    #[must_use]
    pub fn encode(&self, msg_type: i16) -> [u8; MSG_CREATE_ITEM_SIZE] {
        let mut out = [0u8; MSG_CREATE_ITEM_SIZE];
        write_header(
            &mut out,
            MSG_CREATE_ITEM_SIZE as u16,
            msg_type,
            self.id,
            self.client_tick,
        );
        wr_u16(&mut out, 12, self.grid_x);
        wr_u16(&mut out, 14, self.grid_y);
        wr_u16(&mut out, 16, self.item_id);
        encode_item(&self.item, &mut out[18..18 + ITEM_SIZE]);
        out[26] = self.rotate;
        out[27] = self.state;
        out[28] = self.height;
        out[29] = self.create;
        wr_u16(&mut out, 30, self.owner);
        out
    }
}

/// 52-byte movement action packet (`MSG_Action`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgAction {
    pub id: i16,
    pub client_tick: u32,
    pub pos_x: i16,
    pub pos_y: i16,
    pub effect: i32,
    pub speed: i32,
    pub route: [u8; MAX_ROUTE],
    pub target_x: i16,
    pub target_y: i16,
}

impl Default for MsgAction {
    fn default() -> Self {
        Self {
            id: 0,
            client_tick: 0,
            pos_x: 0,
            pos_y: 0,
            effect: 0,
            speed: 0,
            route: [0; MAX_ROUTE],
            target_x: 0,
            target_y: 0,
        }
    }
}

impl MsgAction {
    /// Encodes into canonical 52-byte wire frame.
    #[must_use]
    pub fn encode(&self, msg_type: i16) -> [u8; MSG_ACTION_SIZE] {
        let mut out = [0u8; MSG_ACTION_SIZE];
        write_header(&mut out, MSG_ACTION_SIZE as u16, msg_type, self.id, self.client_tick);
        wr_i16(&mut out, 12, self.pos_x);
        wr_i16(&mut out, 14, self.pos_y);
        wr_i32(&mut out, 16, self.effect);
        wr_i32(&mut out, 20, self.speed);
        out[24..48].copy_from_slice(&self.route);
        wr_i16(&mut out, 48, self.target_x);
        wr_i16(&mut out, 50, self.target_y);
        out
    }
}

/// 232-byte entity spawn packet (`MSG_CreateMob`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgCreateMob {
    pub id: i16,
    pub client_tick: u32,
    pub pos_x: i16,
    pub pos_y: i16,
    pub mob_id: u16,
    pub mob_name: [u8; NAME_LENGTH],
    pub equip: [u16; MAX_EQUIP],
    pub affect: [u16; MAX_AFFECT],
    pub guild: u16,
    pub guild_level: i8,
    pub score: Score,
    pub create_type: u16,
    pub equip2: [u8; 16],
    pub nick: [u8; 26],
    pub server: u8,
}

impl Default for MsgCreateMob {
    fn default() -> Self {
        Self {
            id: 0,
            client_tick: 0,
            pos_x: 0,
            pos_y: 0,
            mob_id: 0,
            mob_name: [0; NAME_LENGTH],
            equip: [0; MAX_EQUIP],
            affect: [0; MAX_AFFECT],
            guild: 0,
            guild_level: 0,
            score: Score::default(),
            create_type: 0,
            equip2: [0; 16],
            nick: [0; 26],
            server: 0,
        }
    }
}

impl MsgCreateMob {
    /// Encodes into canonical 232-byte wire frame.
    #[must_use]
    pub fn encode(&self, msg_type: i16) -> [u8; MSG_CREATE_MOB_SIZE] {
        let mut out = [0u8; MSG_CREATE_MOB_SIZE];
        write_header(
            &mut out,
            MSG_CREATE_MOB_SIZE as u16,
            msg_type,
            self.id,
            self.client_tick,
        );
        encode_create_mob_body(&mut out, self);
        out[228] = self.server;
        out
    }
}

/// 256-byte player-shop spawn packet (`MSG_CreateMobTrade`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgCreateMobTrade {
    pub base: MsgCreateMob,
    pub desc: [u8; MAX_AUTOTRADETITLE],
}

impl Default for MsgCreateMobTrade {
    fn default() -> Self {
        Self {
            base: MsgCreateMob::default(),
            desc: [0; MAX_AUTOTRADETITLE],
        }
    }
}

impl MsgCreateMobTrade {
    /// Encodes into canonical 256-byte wire frame.
    #[must_use]
    pub fn encode(&self, msg_type: i16) -> [u8; MSG_CREATE_MOB_TRADE_SIZE] {
        let mut out = [0u8; MSG_CREATE_MOB_TRADE_SIZE];
        write_header(
            &mut out,
            MSG_CREATE_MOB_TRADE_SIZE as u16,
            msg_type,
            self.base.id,
            self.base.client_tick,
        );
        encode_create_mob_body(&mut out, &self.base);
        out[228..252].copy_from_slice(&self.desc);
        out[252] = self.base.server;
        out
    }
}

fn encode_create_mob_body(out: &mut [u8], m: &MsgCreateMob) {
    wr_i16(out, 12, m.pos_x);
    wr_i16(out, 14, m.pos_y);
    wr_u16(out, 16, m.mob_id);
    out[18..34].copy_from_slice(&m.mob_name);
    for (i, &eq) in m.equip.iter().enumerate() {
        wr_u16(out, 34 + i * 2, eq);
    }
    for (i, &aff) in m.affect.iter().enumerate() {
        wr_u16(out, 66 + i * 2, aff);
    }
    wr_u16(out, 130, m.guild);
    out[132] = m.guild_level as u8;
    encode_score(&m.score, &mut out[136..136 + SCORE_SIZE]);
    wr_u16(out, 184, m.create_type);
    out[186..202].copy_from_slice(&m.equip2);
    out[202..228].copy_from_slice(&m.nick);
}

/// Shared attack header + variable `Dam` payload for `MSG_AttackOne` (`72B`) and `MSG_Attack` (`168B`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MsgAttack {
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
    pub dam: [DamageEntry; MAX_TARGET],
}

impl MsgAttack {
    fn encode_common(&self, out: &mut [u8], size: u16, msg_type: i16, count: usize) {
        write_header(out, size, msg_type, self.id, self.client_tick);
        wr_i32(out, 12, self.fake_exp);
        wr_i32(out, 16, self.req_mp);
        wr_i64(out, 24, self.current_exp);
        wr_i16(out, 32, self.rsv);
        wr_u16(out, 34, self.pos_x);
        wr_u16(out, 36, self.pos_y);
        wr_u16(out, 38, self.target_x);
        wr_u16(out, 40, self.target_y);
        wr_u16(out, 42, self.attacker_id);
        wr_u16(out, 44, self.progress);
        out[46] = self.motion;
        out[47] = self.flag_local;
        out[48] = self.double_critical;
        out[49] = self.skill_parm;
        wr_i32(out, 52, self.current_mp);
        wr_i16(out, 56, self.skill_index);
        for (i, dam) in self.dam.iter().enumerate().take(count) {
            let base = 60 + i * STRUCT_DAM_SIZE;
            wr_u16(out, base, dam.target_id);
            wr_i32(out, base + 4, dam.damage);
        }
    }

    /// Encodes as canonical 72-byte `MSG_AttackOne` wire frame (`dam[0]`).
    #[must_use]
    pub fn encode_one(&self, msg_type: i16) -> [u8; MSG_ATTACK_ONE_SIZE] {
        let mut out = [0u8; MSG_ATTACK_ONE_SIZE];
        self.encode_common(&mut out, MSG_ATTACK_ONE_SIZE as u16, msg_type, 1);
        out
    }

    /// Encodes as canonical 168-byte `MSG_Attack` wire frame (`dam[0..13]`).
    #[must_use]
    pub fn encode_area(&self, msg_type: i16) -> [u8; MSG_ATTACK_SIZE] {
        let mut out = [0u8; MSG_ATTACK_SIZE];
        self.encode_common(&mut out, MSG_ATTACK_SIZE as u16, msg_type, MAX_TARGET);
        out
    }
}
