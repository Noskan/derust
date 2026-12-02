//! Binary codecs for DBSrv <-> NP/Admin packets (`Server_Admin.cpp`, `Basedef.h`).

use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::protocol::account_types::{AccountFile, Mob};
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::{ACCOUNT_FILE_SIZE, ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MOB_SIZE, NAME_LENGTH};

use super::{MsgHeader, WireError, ensure_len, rd_i16, rd_i32, wr_i16, wr_i32};

pub const SZ_NP_ID_PASS: usize = 52;
pub const SZ_NP_REQ_ACCOUNT: usize = 44;
pub const SZ_NP_ACCOUNT_INFO: usize = 8664;
pub const SZ_NP_ENABLE: usize = 36;
pub const SZ_NP_NOTICE: usize = 132;
pub const SZ_NP_DONATE: usize = 32;
pub const SZ_NP_CREATE_CHARACTER: usize = 1056;
pub const SZ_NP_CREATE_CHARACTER_REPLY: usize = 52;

/// `MSG_NPIDPASS` (`52` B, `0x2002`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgNpIdPass {
    pub header: MsgHeader,
    pub account: [u8; ACCOUNTNAME_LENGTH],
    pub encode1: i32,
    pub pass: [u8; ACCOUNTPASS_LENGTH],
    pub encode2: i32,
}

impl MsgNpIdPass {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_NPIDPASS", buf, SZ_NP_ID_PASS)?;
        let mut account = [0u8; ACCOUNTNAME_LENGTH];
        let mut pass = [0u8; ACCOUNTPASS_LENGTH];
        account.copy_from_slice(&buf[12..28]);
        pass.copy_from_slice(&buf[32..48]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            account,
            encode1: rd_i32(buf, 28),
            pass,
            encode2: rd_i32(buf, 48),
        })
    }
}

/// `MSG_NPReqAccount` (`44` B, `0x2003`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgNpReqAccount {
    pub header: MsgHeader,
    pub account: [u8; ACCOUNTNAME_LENGTH],
    pub char_name: [u8; NAME_LENGTH],
}

impl MsgNpReqAccount {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_NPReqAccount", buf, SZ_NP_REQ_ACCOUNT)?;
        let mut account = [0u8; ACCOUNTNAME_LENGTH];
        let mut char_name = [0u8; NAME_LENGTH];
        account.copy_from_slice(&buf[12..28]);
        char_name.copy_from_slice(&buf[28..44]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            account,
            char_name,
        })
    }
}

/// `MSG_NPAccountInfo` (`8664` B, `0x1005` / `0x2006`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgNpAccountInfo {
    pub header: MsgHeader,
    pub account: AccountFile,
    pub session: i16,
    pub state: i16,
}

impl MsgNpAccountInfo {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_NPAccountInfo", buf, SZ_NP_ACCOUNT_INFO)?;
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            account: decode_account_file(&buf[16..16 + ACCOUNT_FILE_SIZE])?,
            session: rd_i16(buf, 8656),
            state: rd_i16(buf, 8658),
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_NPAccountInfo", out, SZ_NP_ACCOUNT_INFO)?;
        out[..SZ_NP_ACCOUNT_INFO].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_NP_ACCOUNT_INFO as u16;
        hdr.encode(out);
        encode_account_file(&self.account, &mut out[16..16 + ACCOUNT_FILE_SIZE])?;
        wr_i16(out, 8656, self.session);
        wr_i16(out, 8658, self.state);
        Ok(SZ_NP_ACCOUNT_INFO)
    }
}

/// `MSG_NPEnable` (`36` B, `_MSG_NPDisable` / `_MSG_NPEnable`).
pub fn decode_np_enable(buf: &[u8]) -> Result<(MsgHeader, [u8; ACCOUNTNAME_LENGTH], i32, i32), WireError> {
    ensure_len("MSG_NPEnable", buf, SZ_NP_ENABLE)?;
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[12..28]);
    Ok((MsgHeader::decode(buf)?, acc, rd_i32(buf, 28), rd_i32(buf, 32)))
}

/// `MSG_NPNotice` (`132` B, `0x3409`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgNpNotice {
    pub header: MsgHeader,
    pub parm1: i32,
    pub parm2: i32,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub text: [u8; 96],
}

impl MsgNpNotice {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_NPNotice", buf, SZ_NP_NOTICE)?;
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        let mut text = [0u8; 96];
        account_name.copy_from_slice(&buf[20..36]);
        text.copy_from_slice(&buf[36..132]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            parm1: rd_i32(buf, 12),
            parm2: rd_i32(buf, 16),
            account_name,
            text,
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_NPNotice", out, SZ_NP_NOTICE)?;
        out[..SZ_NP_NOTICE].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_NP_NOTICE as u16;
        hdr.encode(out);
        wr_i32(out, 12, self.parm1);
        wr_i32(out, 16, self.parm2);
        out[20..36].copy_from_slice(&self.account_name);
        out[36..132].copy_from_slice(&self.text);
        Ok(SZ_NP_NOTICE)
    }
}

/// `MSG_NPDonate` (`32` B, `0x300D`).
pub fn decode_np_donate(buf: &[u8]) -> Result<(MsgHeader, [u8; ACCOUNTNAME_LENGTH], i32), WireError> {
    ensure_len("MSG_NPDonate", buf, SZ_NP_DONATE)?;
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[12..28]);
    Ok((MsgHeader::decode(buf)?, acc, rd_i32(buf, 28)))
}

/// `MSG_NPCreateCharacter` (`1056` B, `0x300B`).
pub fn decode_np_create_character(buf: &[u8]) -> Result<(MsgHeader, i32, [u8; ACCOUNTNAME_LENGTH], Mob), WireError> {
    ensure_len("MSG_NPCreateCharacter", buf, SZ_NP_CREATE_CHARACTER)?;
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&buf[16..32]);
    Ok((
        MsgHeader::decode(buf)?,
        rd_i32(buf, 12),
        acc,
        decode_mob(&buf[32..32 + MOB_SIZE]),
    ))
}

/// `MSG_NPCreateCharacter_Reply` (`52` B, `0x300C`).
pub fn encode_np_create_character_reply(
    id: u16,
    slot: i32,
    account: &[u8; ACCOUNTNAME_LENGTH],
    result: i32,
    name: &[u8; NAME_LENGTH],
) -> Vec<u8> {
    let mut out = vec![0u8; SZ_NP_CREATE_CHARACTER_REPLY];
    MsgHeader::new(
        SZ_NP_CREATE_CHARACTER_REPLY,
        super::opcodes::NP_CREATE_CHARACTER_REPLY,
        id,
    )
    .encode(&mut out);
    wr_i32(&mut out, 12, slot);
    out[16..32].copy_from_slice(account);
    wr_i32(&mut out, 32, result);
    out[36..52].copy_from_slice(name);
    out
}
