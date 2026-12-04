//! Binary codecs for notices, items, donations, primary account, PIN, capsule, and transfer packets.

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, NAME_LENGTH};

use super::{MsgHeader, WireError, ensure_len, rd_i32, rd_u32, wr_i16, wr_i32, wr_u16, wr_u32};

pub const SZ_DB_CHECK_PRIMARY_ACCOUNT: usize = 44;
pub const SZ_DB_PRIMARY_ACCOUNT: usize = 32;
pub const SZ_DB_SEND_ITEM: usize = 40;
pub const SZ_DB_SEND_DONATE: usize = 36;
pub const SZ_DB_CLIENT_MESSAGE: usize = 108;
pub const SZ_DB_NOTICE: usize = 108;
pub const SZ_MAGIC_TRUMPET: usize = 160;
pub const SZ_MESSAGE_DB_IMPLE: usize = 112;
pub const SZ_MESSAGE_DB_RECORD: usize = 268;
pub const SZ_DB_ACTIVATE_PIN_CODE: usize = 104;
pub const SZ_DB_OUT_CAPSULE: usize = 56;
pub const SZ_CNF_CAPSULE_INFO: usize = 56;
pub const SZ_REQ_TRANSPER: usize = 52;

/// `MSG_DBCheckPrimaryAccount` (`44` B, `0x0414`).
pub fn encode_check_primary_account(id: u16, account: &[u8; ACCOUNTNAME_LENGTH], mac: &[i32; 4]) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_CHECK_PRIMARY_ACCOUNT];
    MsgHeader::new(
        SZ_DB_CHECK_PRIMARY_ACCOUNT,
        super::opcodes::DB_CHECK_PRIMARY_ACCOUNT,
        id,
    )
    .encode(&mut out);
    out[12..28].copy_from_slice(account);
    for (i, &m) in mac.iter().enumerate() {
        wr_u32(&mut out, 28 + i * 4, m as u32);
    }
    out
}

/// `MSG_DBPrimaryAccount` (`32` B, `0x0817`).
pub fn decode_primary_account(buf: &[u8]) -> Result<(MsgHeader, [i32; 4], u32), WireError> {
    ensure_len("MSG_DBPrimaryAccount", buf, SZ_DB_PRIMARY_ACCOUNT)?;
    let mac = [rd_i32(buf, 12), rd_i32(buf, 16), rd_i32(buf, 20), rd_i32(buf, 24)];
    Ok((MsgHeader::decode(buf)?, mac, rd_u32(buf, 28)))
}

/// `MSG_DBSendItem` (`40` B, `0x0C0F`).
pub fn encode_db_send_item(id: u16, result: i32, account: &[u8; ACCOUNTNAME_LENGTH], item: &Item) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_SEND_ITEM];
    MsgHeader::new(SZ_DB_SEND_ITEM, super::opcodes::DB_SEND_ITEM, id).encode(&mut out);
    wr_i32(&mut out, 12, result);
    out[16..32].copy_from_slice(account);
    encode_item(item, &mut out[32..40]);
    out
}

/// `MSG_DBSendItem` decode (`40` B).
pub fn decode_db_send_item(buf: &[u8]) -> Result<(MsgHeader, i32, [u8; ACCOUNTNAME_LENGTH], Item), WireError> {
    ensure_len("MSG_DBSendItem", buf, SZ_DB_SEND_ITEM)?;
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[16..32]);
    Ok((MsgHeader::decode(buf)?, rd_i32(buf, 12), acc, decode_item(&buf[32..40])))
}

/// `MSG_DBSendDonate` (`36` B, `0x0C11`).
pub fn encode_db_send_donate(id: u16, result: i32, account: &[u8; ACCOUNTNAME_LENGTH], donate: i32) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_SEND_DONATE];
    MsgHeader::new(SZ_DB_SEND_DONATE, super::opcodes::DB_SEND_DONATE, id).encode(&mut out);
    wr_i32(&mut out, 12, result);
    out[16..32].copy_from_slice(account);
    wr_i32(&mut out, 32, donate);
    out
}

/// `MSG_DBClientMessage` (`108` B, `0x0413`) and `MSG_DBNotice` (`108` B, `0x0D1E`).
pub fn encode_db_text_96(kind: i16, id: u16, msg: &str) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_CLIENT_MESSAGE];
    MsgHeader::new(SZ_DB_CLIENT_MESSAGE, kind, id).encode(&mut out);
    let txt: [u8; 96] = super::write_cstr(msg.as_bytes());
    out[12..108].copy_from_slice(&txt);
    out
}

/// `MSG_MessageDBImple` (`112` B, `0x0C0B`).
pub fn decode_message_db_imple(buf: &[u8]) -> Result<(MsgHeader, i32, [u8; 96]), WireError> {
    ensure_len("MSG_MessageDBImple", buf, SZ_MESSAGE_DB_IMPLE)?;
    let mut s = [0u8; 96];
    s.copy_from_slice(&buf[16..112]);
    Ok((MsgHeader::decode(buf)?, rd_i32(buf, 12), s))
}

/// `MSG_MessageDBRecord` (`268` B, `0x080C`).
pub fn decode_message_db_record(buf: &[u8]) -> Result<(MsgHeader, [u8; 256]), WireError> {
    ensure_len("MSG_MessageDBRecord", buf, SZ_MESSAGE_DB_RECORD)?;
    let mut r = [0u8; 256];
    r.copy_from_slice(&buf[12..268]);
    Ok((MsgHeader::decode(buf)?, r))
}

/// `MSG_CNFCapsuleInfo` (`56` B, `0x0DC3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MsgCnfCapsuleInfo {
    pub header: MsgHeader,
    pub c_index: u32,
    pub class: i16,
    pub level: i16,
    pub s_str: i16,
    pub s_int: i16,
    pub s_dex: i16,
    pub s_con: i16,
    pub mastery: [i16; 4],
    pub skill: [i16; 9],
    pub quest: i16,
}

impl MsgCnfCapsuleInfo {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_CNFCapsuleInfo", out, SZ_CNF_CAPSULE_INFO)?;
        out[..SZ_CNF_CAPSULE_INFO].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_CNF_CAPSULE_INFO as u16;
        hdr.encode(out);
        wr_u32(out, 12, self.c_index);
        wr_i16(out, 16, self.class);
        wr_i16(out, 18, self.level);
        wr_i16(out, 20, self.s_str);
        wr_i16(out, 22, self.s_int);
        wr_i16(out, 24, self.s_dex);
        wr_i16(out, 26, self.s_con);
        for (i, &m) in self.mastery.iter().enumerate() {
            wr_i16(out, 28 + i * 2, m);
        }
        for (i, &s) in self.skill.iter().enumerate() {
            wr_i16(out, 36 + i * 2, s);
        }
        wr_i16(out, 54, self.quest);
        Ok(SZ_CNF_CAPSULE_INFO)
    }
}

/// `MSG_DBOutCapsule` (`56` B, `0x0C3E`).
pub fn decode_db_out_capsule(buf: &[u8]) -> Result<(MsgHeader, i32, i32, i32, [u8; NAME_LENGTH]), WireError> {
    ensure_len("MSG_DBOutCapsule", buf, SZ_DB_OUT_CAPSULE)?;
    let mut mob_name = [0u8; NAME_LENGTH];
    mob_name.copy_from_slice(&buf[38..54]);
    Ok((
        MsgHeader::decode(buf)?,
        rd_i32(buf, 12),
        rd_i32(buf, 16),
        rd_i32(buf, 20),
        mob_name,
    ))
}

/// `MSG_DBActivatePinCode` (`104` B, `0x0816`) size validation.
pub fn validate_activate_pin_size(buf: &[u8]) -> Result<MsgHeader, WireError> {
    ensure_len("MSG_DBActivatePinCode", buf, SZ_DB_ACTIVATE_PIN_CODE)?;
    MsgHeader::decode(buf)
}

/// Decoded fields of `_MSG_ReqTransper`.
pub type ReqTransperParts = (MsgHeader, i32, i32, [u8; NAME_LENGTH], [u8; NAME_LENGTH]);

/// `MSG_ReqTransper` (`52` B, `0x0FAA`) decode helper.
pub fn decode_req_transper(buf: &[u8]) -> Result<ReqTransperParts, WireError> {
    ensure_len("MSG_ReqTransper", buf, SZ_REQ_TRANSPER)?;
    let mut old_name = [0u8; NAME_LENGTH];
    let mut new_name = [0u8; NAME_LENGTH];
    old_name.copy_from_slice(&buf[20..36]);
    new_name.copy_from_slice(&buf[36..52]);
    Ok((
        MsgHeader::decode(buf)?,
        rd_i32(buf, 12),
        rd_i32(buf, 16),
        old_name,
        new_name,
    ))
}

/// Encodes `MSG_MagicTrumpet` (`160` B, `0x0D1D`).
pub fn encode_magic_trumpet(id: u16, mob_name: &[u8; NAME_LENGTH], msg: &str, color: u16) -> Vec<u8> {
    let mut out = vec![0u8; SZ_MAGIC_TRUMPET];
    MsgHeader::new(SZ_MAGIC_TRUMPET, super::opcodes::MAGIC_TRUMPET, id).encode(&mut out);
    out[12..28].copy_from_slice(mob_name);
    let txt: [u8; 128] = super::write_cstr(msg.as_bytes());
    out[28..156].copy_from_slice(&txt);
    wr_u16(&mut out, 156, color);
    out
}
