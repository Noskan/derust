//! Stateful outgoing `SendFunc` wire packet encoders (`ShopList`, `Party`, `Carry`, `HpMp`, `Affect`, `AutoTrade`).

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::encode_item;
use dbsrv_core::protocol::types::{Affect, Item};

use crate::tables::{MAX_AFFECT, MAX_AUTOTRADE, MAX_AUTOTRADETITLE, MAX_CARRY, MAX_SHOPLIST, NAME_LENGTH};

use super::{wr_i16, wr_i32, wr_u16, write_header};
use crate::packets::send_packets::{wr_u32, wr_u64};

pub const MSG_SHOP_LIST_SIZE: usize = 236;
pub const MSG_SEND_REQ_PARTY_SIZE: usize = 44;
pub const MSG_CNF_ADD_PARTY_SIZE: usize = 40;
pub const MSG_UPDATE_CARRY_SIZE: usize = 528;
pub const MSG_SET_HP_MP_SIZE: usize = 28;
pub const MSG_SET_HP_MODE_SIZE: usize = 20;
pub const MSG_SEND_AFFECT_SIZE: usize = 268;
pub const MSG_SEND_AUTO_TRADE_SIZE: usize = 196;

/// Encodes `MSG_ShopList` (`236B`).
#[must_use]
pub fn encode_shop_list(
    opcode: i16,
    id: i16,
    tick: u32,
    shop_type: i32,
    items: &[Item; MAX_SHOPLIST],
    tax: i32,
) -> [u8; MSG_SHOP_LIST_SIZE] {
    let mut out = [0u8; MSG_SHOP_LIST_SIZE];
    write_header(&mut out, MSG_SHOP_LIST_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, shop_type);
    for (i, it) in items.iter().enumerate() {
        encode_item(it, &mut out[16 + i * ITEM_SIZE..16 + (i + 1) * ITEM_SIZE]);
    }
    wr_i32(&mut out, 232, tax);
    out
}

/// 26-byte `STRUCT_PARTY` wire element.
pub struct PartyMemberWire<'a> {
    pub class: u8,
    pub party_pos: i8,
    pub level: i16,
    pub max_hp: i16,
    pub hp: i16,
    pub party_id: i16,
    pub mob_name: &'a [u8; NAME_LENGTH],
}

fn write_party_member(buf: &mut [u8], m: &PartyMemberWire<'_>) {
    buf[0] = m.class;
    buf[1] = m.party_pos as u8;
    wr_i16(buf, 2, m.level);
    wr_i16(buf, 4, m.max_hp);
    wr_i16(buf, 6, m.hp);
    wr_i16(buf, 8, m.party_id);
    buf[10..10 + NAME_LENGTH].copy_from_slice(m.mob_name);
}

/// Encodes `MSG_SendReqParty` (`44B`).
#[must_use]
pub fn encode_send_req_party(
    opcode: i16,
    id: i16,
    tick: u32,
    leader: &PartyMemberWire<'_>,
    target_id: i32,
) -> [u8; MSG_SEND_REQ_PARTY_SIZE] {
    let mut out = [0u8; MSG_SEND_REQ_PARTY_SIZE];
    write_header(&mut out, MSG_SEND_REQ_PARTY_SIZE as u16, opcode, id, tick);
    write_party_member(&mut out[12..38], leader);
    wr_i32(&mut out, 40, target_id);
    out
}

/// Encodes `MSG_CNFAddParty` (`40B`).
#[must_use]
pub fn encode_cnf_add_party(
    opcode: i16,
    id: i16,
    tick: u32,
    party: &PartyMemberWire<'_>,
) -> [u8; MSG_CNF_ADD_PARTY_SIZE] {
    let mut out = [0u8; MSG_CNF_ADD_PARTY_SIZE];
    write_header(&mut out, MSG_CNF_ADD_PARTY_SIZE as u16, opcode, id, tick);
    write_party_member(&mut out[12..38], party);
    out
}

/// Encodes `MSG_UpdateCarry` (`528B`).
#[must_use]
pub fn encode_update_carry(
    opcode: i16,
    id: i16,
    tick: u32,
    carry: &[Item; MAX_CARRY],
    coin: i32,
) -> [u8; MSG_UPDATE_CARRY_SIZE] {
    let mut out = [0u8; MSG_UPDATE_CARRY_SIZE];
    write_header(&mut out, MSG_UPDATE_CARRY_SIZE as u16, opcode, id, tick);
    for (i, it) in carry.iter().enumerate() {
        encode_item(it, &mut out[12 + i * ITEM_SIZE..12 + (i + 1) * ITEM_SIZE]);
    }
    wr_i32(&mut out, 524, coin);
    out
}

/// Encodes `MSG_SetHpMp` (`28B`).
#[must_use]
pub fn encode_set_hp_mp(
    opcode: i16,
    id: i16,
    tick: u32,
    hp: i32,
    mp: i32,
    req_hp: i32,
    req_mp: i32,
) -> [u8; MSG_SET_HP_MP_SIZE] {
    let mut out = [0u8; MSG_SET_HP_MP_SIZE];
    write_header(&mut out, MSG_SET_HP_MP_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, hp);
    wr_i32(&mut out, 16, mp);
    wr_i32(&mut out, 20, req_hp);
    wr_i32(&mut out, 24, req_mp);
    out
}

/// Encodes `MSG_SetHpMode` (`20B`).
#[must_use]
pub fn encode_set_hp_mode(opcode: i16, id: i16, tick: u32, hp: u32, mode: i16) -> [u8; MSG_SET_HP_MODE_SIZE] {
    let mut out = [0u8; MSG_SET_HP_MODE_SIZE];
    write_header(&mut out, MSG_SET_HP_MODE_SIZE as u16, opcode, id, tick);
    wr_u32(&mut out, 12, hp);
    wr_i16(&mut out, 16, mode);
    out
}

/// Encodes `MSG_SendAffect` (`268B`).
#[must_use]
pub fn encode_send_affect(
    opcode: i16,
    id: i16,
    tick: u32,
    affects: &[Affect; MAX_AFFECT],
) -> [u8; MSG_SEND_AFFECT_SIZE] {
    let mut out = [0u8; MSG_SEND_AFFECT_SIZE];
    write_header(&mut out, MSG_SEND_AFFECT_SIZE as u16, opcode, id, tick);
    for (i, a) in affects.iter().enumerate() {
        let off = 12 + i * 8;
        out[off] = a.kind;
        out[off + 1] = a.level;
        wr_u16(&mut out, off + 2, a.value);
        wr_u32(&mut out, off + 4, a.time);
    }
    out
}

/// Encodes `MSG_SendAutoTrade` (`196B`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_send_auto_trade(
    opcode: i16,
    id: i16,
    tick: u32,
    title: &[u8; MAX_AUTOTRADETITLE],
    items: &[Item; MAX_AUTOTRADE],
    carry_pos: &[i8; MAX_AUTOTRADE],
    coin: &[i32; MAX_AUTOTRADE],
    tax: i16,
    index: i16,
) -> [u8; MSG_SEND_AUTO_TRADE_SIZE] {
    let mut out = [0u8; MSG_SEND_AUTO_TRADE_SIZE];
    write_header(&mut out, MSG_SEND_AUTO_TRADE_SIZE as u16, opcode, id, tick);
    out[12..12 + MAX_AUTOTRADETITLE].copy_from_slice(title);
    for (i, it) in items.iter().enumerate() {
        encode_item(it, &mut out[36 + i * ITEM_SIZE..36 + (i + 1) * ITEM_SIZE]);
    }
    for (i, &cp) in carry_pos.iter().enumerate() {
        out[132 + i] = cp as u8;
    }
    for (i, &c) in coin.iter().enumerate() {
        wr_i32(&mut out, 144 + i * 4, c);
    }
    wr_i16(&mut out, 192, tax);
    wr_i16(&mut out, 194, index);
    let _ = wr_u64;
    out
}

/// Wire size of `MSG_SetHpDam` (`20B`, including zeroed trailing 2-byte alignment pad).
pub const MSG_SET_HP_DAM_SIZE: usize = 20;

/// Saturates signed 32-bit damage/healing delta into wire `i16` (`Basedef.h::SetHpDamValue`).
#[must_use]
#[inline]
pub const fn set_hp_dam_value(dam: i32) -> i16 {
    if dam > 32_767 {
        32_767
    } else if dam < -32_768 {
        -32_768
    } else {
        dam as i16
    }
}

/// Encodes `MSG_SetHpDam` (`20B`), eliminating the C++ stack leak in padding bytes `[18..20]`.
#[must_use]
pub fn encode_set_hp_dam(opcode: i16, id: i16, tick: u32, hp: i32, dam: i32) -> [u8; MSG_SET_HP_DAM_SIZE] {
    let mut out = [0u8; MSG_SET_HP_DAM_SIZE];
    write_header(&mut out, MSG_SET_HP_DAM_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, hp);
    wr_i16(&mut out, 16, set_hp_dam_value(dam));
    out
}

/// Wire size of `MSG_GuildInfo` (`24B`, including zeroed trailing alignment pad byte `[23]`).
pub const MSG_GUILD_INFO_SIZE: usize = 24;

/// Encodes `MSG_GuildInfo` (`24B`), zeroing uninitialized C++ stack bytes (`CWarTower.cpp:83`).
#[must_use]
pub fn encode_guild_info(
    opcode: i16,
    id: i16,
    tick: u32,
    guild: i32,
    info: &dbsrv_core::guild::GuildInfo,
) -> [u8; MSG_GUILD_INFO_SIZE] {
    let mut out = [0u8; MSG_GUILD_INFO_SIZE];
    write_header(&mut out, MSG_GUILD_INFO_SIZE as u16, opcode, id, tick);
    wr_i32(&mut out, 12, guild);
    wr_i16(&mut out, 16, info.fame);
    out[18] = info.clan as u8;
    out[19] = info.citizen as u8;
    out[20] = info.sub1 as u8;
    out[21] = info.sub2 as u8;
    out[22] = info.sub3 as u8;
    out
}

/// Wire size of `MSG_UpdateItem` (`20B`, `ProtocolLayoutCheck.cpp`).
pub const MSG_UPDATE_ITEM_SIZE: usize = 20;

/// Wire size of `MSG_UpdateExpRanking` (`64B`, `12B` header + `52B` packed `STRUCT_RANKING`).
pub const MSG_UPDATE_EXP_RANKING_SIZE: usize = 64;

/// Wire size of `MSG_MessageDBRecord` (`12B` header + `256B` NUL-terminated ASCII record).
pub const MSG_MESSAGE_DB_RECORD_SIZE: usize = 268;

/// Encodes `MSG_MessageDBRecord` (`268B`), zero-padding trailing `Record[256]` bytes.
#[must_use]
pub fn encode_message_db_record(opcode: i16, id: i16, tick: u32, record: &[u8]) -> [u8; MSG_MESSAGE_DB_RECORD_SIZE] {
    let mut out = [0u8; MSG_MESSAGE_DB_RECORD_SIZE];
    write_header(&mut out, MSG_MESSAGE_DB_RECORD_SIZE as u16, opcode, id, tick);
    let end = record.iter().position(|&b| b == 0).unwrap_or(record.len()).min(255);
    out[12..12 + end].copy_from_slice(&record[..end]);
    out
}

/// Exp ranking payload fields (`Basedef.h::STRUCT_RANKING`).
pub struct RankingWire<'a> {
    pub name: &'a [u8],
    pub value: i64,
    pub class_master: i32,
    pub level: i32,
    pub class: i32,
}

/// Encodes `MSG_UpdateExpRanking` (`64B`), zero-padding trailing `Name[32]` bytes.
#[must_use]
pub fn encode_update_exp_ranking(
    opcode: i16,
    id: i16,
    tick: u32,
    rank: &RankingWire<'_>,
) -> [u8; MSG_UPDATE_EXP_RANKING_SIZE] {
    let mut out = [0u8; MSG_UPDATE_EXP_RANKING_SIZE];
    write_header(&mut out, MSG_UPDATE_EXP_RANKING_SIZE as u16, opcode, id, tick);
    let end = rank
        .name
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(rank.name.len())
        .min(32);
    out[12..12 + end].copy_from_slice(&rank.name[..end]);
    out[44..52].copy_from_slice(&rank.value.to_le_bytes());
    wr_i32(&mut out, 52, rank.class_master);
    wr_i32(&mut out, 56, rank.level);
    wr_i32(&mut out, 60, rank.class);
    out
}

/// Interactive world gate/item state message (`Basedef.h::MSG_UpdateItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MsgUpdateItem {
    pub opcode: i16,
    pub id: i16,
    pub tick: u32,
    pub item_id: i32,
    pub state: i16,
    pub height: i8,
}

impl MsgUpdateItem {
    /// Encodes `MSG_UpdateItem` (`20B`), zeroing the dummy alignment byte `[19]`.
    #[must_use]
    pub fn encode(&self) -> [u8; MSG_UPDATE_ITEM_SIZE] {
        let mut out = [0u8; MSG_UPDATE_ITEM_SIZE];
        write_header(&mut out, MSG_UPDATE_ITEM_SIZE as u16, self.opcode, self.id, self.tick);
        wr_i32(&mut out, 12, self.item_id);
        wr_i16(&mut out, 16, self.state);
        out[18] = self.height as u8;
        out
    }
}

/// Wire size of `MSG_GuildZoneReport` (`12B` header + `5 * i32` guild IDs).
pub const MSG_GUILD_ZONE_REPORT_SIZE: usize = 32;

/// Encodes `MSG_GuildZoneReport` (`32B`) for DB server notifications (`GuildZoneReport`).
#[must_use]
pub fn encode_guild_zone_report(
    opcode: i16,
    server_index: i16,
    tick: u32,
    guilds: &[i32; 5],
) -> [u8; MSG_GUILD_ZONE_REPORT_SIZE] {
    let mut out = [0u8; MSG_GUILD_ZONE_REPORT_SIZE];
    write_header(&mut out, MSG_GUILD_ZONE_REPORT_SIZE as u16, opcode, server_index, tick);
    for (idx, &guild) in guilds.iter().enumerate() {
        wr_i32(&mut out, 12 + idx * 4, guild);
    }
    out
}

/// Wire size of `MSG_AcceptParty` (`12B` header + `i16 LeaderID` + `16B MobName` + `2B` tail padding).
pub const MSG_ACCEPT_PARTY_SIZE: usize = 32;

/// Encodes `MSG_AcceptParty` (`32B`) for synthetic leader reassignment (`WorldEventSystem.cpp::RemoveParty`).
#[must_use]
pub fn encode_accept_party(opcode: i16, tick: u32, leader_id: i16, mob_name: &[u8]) -> [u8; MSG_ACCEPT_PARTY_SIZE] {
    let mut out = [0u8; MSG_ACCEPT_PARTY_SIZE];
    write_header(&mut out, MSG_ACCEPT_PARTY_SIZE as u16, opcode, 0, tick);
    wr_i16(&mut out, 12, leader_id);
    let end = mob_name.iter().position(|&b| b == 0).unwrap_or(mob_name.len()).min(16);
    out[14..14 + end].copy_from_slice(&mob_name[..end]);
    out
}
