//! Length-validated wire codecs for DB-to-Game and Save packets (`Basedef.h`).

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::mob_codec::{encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_SERVER, MOB_SIZE, MOBEXTRA_SIZE};

use crate::tables::MAX_GUILDZONE;
use crate::tables::db_message_tables::MAX_ITEM_HANDOFF;

use super::{copy_cstr_prefix, wr_i32, wr_u16, write_header};

pub const MSG_SAVE_MOB_SIZE: usize = 3352;
pub const MSG_DB_SEND_ITEM_SIZE: usize = 40;
pub const MSG_DB_SEND_DONATE_SIZE: usize = 36;
pub const MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE: usize = 44;
pub const MSG_NP_NOTICE_SIZE: usize = 132;
pub const MSG_MESSAGE_DB_IMPLE_SIZE: usize = 112;
pub const MSG_DB_SAVING_QUIT_SIZE: usize = 32;
pub const MSG_DB_NOTICE_SIZE: usize = 108;
pub const MSG_DB_CLIENT_MESSAGE_SIZE: usize = 108;
pub const MSG_DB_CNF_SERVER_CHANGE_SIZE: usize = 80;
pub const MSG_CNF_CAPSULE_INFO_SIZE: usize = 56;
pub const MSG_REQ_TRANSPER_SIZE: usize = 52;
pub const MSG_SEND_EXP_RANKING_SIZE: usize = 172;
pub const MSG_MAGIC_TRUMPET_SIZE: usize = 160;
pub const MSG_GUILD_REPORT_SIZE: usize = 212;
pub const MSG_STANDARD_PARM2_SIZE_REF: usize = 20;
pub const MSG_STANDARD_PARM3_SIZE: usize = 24;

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

#[inline]
pub(crate) fn rd_i64(b: &[u8], off: usize) -> i64 {
    i64::from_le_bytes(b[off..off + 8].try_into().unwrap_or([0; 8]))
}

#[inline]
pub fn decode_header(buf: &[u8]) -> Option<(u16, i16, i16, u32)> {
    if buf.len() < 12 {
        return None;
    }
    Some((rd_u16(buf, 0), rd_i16(buf, 4), rd_i16(buf, 6), rd_u32(buf, 8)))
}

#[inline]
pub fn encode_affects_wire(affects: &[Affect; MAX_AFFECT], out: &mut [u8]) {
    for (i, af) in affects.iter().enumerate() {
        let p = i * 8;
        out[p] = af.kind;
        out[p + 1] = af.level;
        wr_u16(out, p + 2, af.value);
        wr_u32_local(out, p + 4, af.time);
    }
}

#[inline]
pub fn decode_affects_wire(buf: &[u8]) -> [Affect; MAX_AFFECT] {
    let mut out = [Affect {
        kind: 0,
        level: 0,
        value: 0,
        time: 0,
    }; MAX_AFFECT];
    for (i, af) in out.iter_mut().enumerate() {
        let p = i * 8;
        *af = Affect {
            kind: buf[p],
            level: buf[p + 1],
            value: rd_u16(buf, p + 2),
            time: rd_u32(buf, p + 4),
        };
    }
    out
}

#[inline]
fn wr_u32_local(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Shared payload builder for `MSG_DBSaveMob` (`0x0807`) and `MSG_SavingQuit` (`0x0806`) — `3352` B.
pub struct SaveMobPayload<'a> {
    pub opcode: i16,
    pub conn: i16,
    pub client_tick: u32,
    pub slot: i32,
    pub mob: &'a Mob,
    pub cargo: &'a [Item; MAX_CARGO],
    pub coin: i32,
    pub short_skill: &'a [u8; 16],
    pub account_name: &'a [u8; ACCOUNTNAME_LENGTH],
    pub export: i32,
    pub extra: &'a MobExtra,
    pub affect: &'a [Affect; MAX_AFFECT],
    pub donate: i32,
    pub handoff_count: i32,
    pub handoffs: &'a [ItemHandoff; MAX_ITEM_HANDOFF],
}

/// Encodes `MSG_DBSaveMob` or `MSG_SavingQuit` into `out[3352]` without heap allocation.
pub fn encode_save_mob_into(p: &SaveMobPayload<'_>, out: &mut [u8; MSG_SAVE_MOB_SIZE]) {
    out.fill(0);
    write_header(out, MSG_SAVE_MOB_SIZE as u16, p.opcode, p.conn, p.client_tick);
    wr_i32(out, 12, p.slot);
    encode_mob(p.mob, &mut out[16..16 + MOB_SIZE]);
    for (i, it) in p.cargo.iter().enumerate() {
        encode_item(it, &mut out[1040 + i * 8..1040 + (i + 1) * 8]);
    }
    wr_i32(out, 2064, p.coin);
    out[2068..2084].copy_from_slice(p.short_skill);
    copy_cstr_prefix(&mut out[2084..2100], p.account_name);
    wr_i32(out, 2100, p.export);
    encode_mob_extra(p.extra, &mut out[2104..2104 + MOBEXTRA_SIZE]);
    encode_affects_wire(p.affect, &mut out[2640..2896]);
    wr_i32(out, 2896, p.donate);
    let hc = p.handoff_count.clamp(0, MAX_ITEM_HANDOFF as i32);
    wr_i32(out, 2900, hc);
    for (i, h) in p.handoffs.iter().take(hc as usize).enumerate() {
        let base = 2904 + i * 28;
        copy_cstr_prefix(&mut out[base..base + ACCOUNTNAME_LENGTH], &h.from_account);
        wr_i32(out, base + 16, h.from_carry);
        encode_item(&h.item, &mut out[base + 20..base + 28]);
    }
}

/// Encodes `MSG_DBSaveMob` or `MSG_SavingQuit` into `3352` bytes matching `Basedef.h`.
#[must_use]
pub fn encode_save_mob(p: &SaveMobPayload<'_>) -> Vec<u8> {
    let mut out = vec![0u8; MSG_SAVE_MOB_SIZE];
    let buf: &mut [u8; MSG_SAVE_MOB_SIZE] = out.as_mut_slice().try_into().expect("fixed length");
    encode_save_mob_into(p, buf);
    out
}

/// Decodes `MSG_GuildReport` (`212` B, `0x0427`) `ChargedGuildList[10][5]`.
#[must_use]
pub fn decode_guild_report(buf: &[u8]) -> Option<[[i32; MAX_GUILDZONE]; MAX_SERVER]> {
    if buf.len() < MSG_GUILD_REPORT_SIZE {
        return None;
    }
    let mut charged = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
    for (srv, row) in charged.iter_mut().enumerate() {
        for (z, cell) in row.iter_mut().enumerate() {
            *cell = rd_i32(buf, 12 + (srv * MAX_GUILDZONE + z) * 4);
        }
    }
    Some(charged)
}

/// Decodes `MSG_DBCheckPrimaryAccount` (`44` B, `0x0414`) into `(account, mac)`.
#[must_use]
pub fn decode_check_primary_account(buf: &[u8]) -> Option<([u8; ACCOUNTNAME_LENGTH], [i32; 4])> {
    if buf.len() < MSG_DB_CHECK_PRIMARY_ACCOUNT_SIZE {
        return None;
    }
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[12..28]);
    let mac = [rd_i32(buf, 28), rd_i32(buf, 32), rd_i32(buf, 36), rd_i32(buf, 40)];
    Some((acc, mac))
}

/// Decodes `MSG_DBSendItem` (`40` B, `0x0C0F`) -> `(result, account, item)`.
#[must_use]
pub fn decode_db_send_item(buf: &[u8]) -> Option<(i32, [u8; ACCOUNTNAME_LENGTH], Item)> {
    if buf.len() < MSG_DB_SEND_ITEM_SIZE {
        return None;
    }
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[16..32]);
    Some((rd_i32(buf, 12), acc, decode_item(&buf[32..40])))
}

/// Decodes `MSG_DBSendDonate` (`36` B, `0x0C11`) -> `(result, account, donate)`.
#[must_use]
pub fn decode_db_send_donate(buf: &[u8]) -> Option<(i32, [u8; ACCOUNTNAME_LENGTH], i32)> {
    if buf.len() < MSG_DB_SEND_DONATE_SIZE {
        return None;
    }
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[16..32]);
    Some((rd_i32(buf, 12), acc, rd_i32(buf, 32)))
}

/// Encodes a mutated result into an existing `MSG_DBSendItem` or `MSG_DBSendDonate` buffer.
#[must_use]
pub fn patch_i32_field(buf: &[u8], offset: usize, val: i32) -> Vec<u8> {
    let mut out = buf.to_vec();
    if out.len() >= offset + 4 {
        wr_i32(&mut out, offset, val);
    }
    out
}

/// Encodes `MSG_STANDARDPARM3` (`24` B).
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

/// Builds a client-bound copy of `MSG_STANDARD` / `MSG_STANDARDPARM` / fixed packet with updated header fields.
#[must_use]
pub fn rewrite_packet_header(
    buf: &[u8],
    size: usize,
    new_type: Option<i16>,
    new_id: Option<i16>,
    tick: u32,
) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let n = buf.len().min(size);
    out[..n].copy_from_slice(&buf[..n]);
    let orig_type = if buf.len() >= 6 { rd_i16(buf, 4) } else { 0 };
    let orig_id = if buf.len() >= 8 { rd_i16(buf, 6) } else { 0 };
    write_header(
        &mut out,
        size as u16,
        new_type.unwrap_or(orig_type),
        new_id.unwrap_or(orig_id),
        tick,
    );
    out
}
