//! Binary codecs for account & character login wire packets (`Basedef.h`).

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::account_types::{Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra, encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, MOB_SIZE, MOBEXTRA_SIZE};

use super::{
    MsgHeader, WireError, decode_affects, decode_sel_char, encode_affects, encode_sel_char, ensure_len, rd_i16, rd_i32,
    rd_u16, wr_i16, wr_i32, wr_u16,
};

pub const SZ_ACCOUNT_LOGIN: usize = 120;
pub const SZ_CNF_ACCOUNT_LOGIN: usize = 1928;
pub const SZ_CHARACTER_LOGIN: usize = 36;
pub const SZ_CNF_CHARACTER_LOGIN: usize = 2632;

/// `MSG_AccountLogin` (`120` B, `_MSG_DBAccountLogin` = `0x0803`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgAccountLogin {
    pub header: MsgHeader,
    pub account_pass: [u8; ACCOUNTPASS_LENGTH],
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub tid: [u8; 52],
    pub version: i32,
    pub force: i32,
    pub mac: [i32; 4],
}

impl MsgAccountLogin {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_AccountLogin", buf, SZ_ACCOUNT_LOGIN)?;
        let mut account_pass = [0u8; ACCOUNTPASS_LENGTH];
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        let mut tid = [0u8; 52];
        account_pass.copy_from_slice(&buf[12..28]);
        account_name.copy_from_slice(&buf[28..44]);
        tid.copy_from_slice(&buf[44..96]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            account_pass,
            account_name,
            tid,
            version: rd_i32(buf, 96),
            force: rd_i32(buf, 100),
            mac: [rd_i32(buf, 104), rd_i32(buf, 108), rd_i32(buf, 112), rd_i32(buf, 116)],
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_AccountLogin", out, SZ_ACCOUNT_LOGIN)?;
        out[..SZ_ACCOUNT_LOGIN].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_ACCOUNT_LOGIN as u16;
        hdr.encode(out);
        out[12..28].copy_from_slice(&self.account_pass);
        out[28..44].copy_from_slice(&self.account_name);
        out[44..96].copy_from_slice(&self.tid);
        wr_i32(out, 96, self.version);
        wr_i32(out, 100, self.force);
        for (i, &m) in self.mac.iter().enumerate() {
            wr_i32(out, 104 + i * 4, m);
        }
        Ok(SZ_ACCOUNT_LOGIN)
    }
}

/// `MSG_DBCNFAccountLogin` (`1928` B, `_MSG_DBCNFAccountLogin` = `0x0416`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgDbCnfAccountLogin {
    pub header: MsgHeader,
    pub hash_key_table: [u8; 16],
    pub unknow_28: i32,
    pub sel: SelChar,
    pub cargo: [Item; MAX_CARGO],
    pub coin: i32,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub keys: [u8; 12],
}

impl MsgDbCnfAccountLogin {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_DBCNFAccountLogin", buf, SZ_CNF_ACCOUNT_LOGIN)?;
        let mut hash_key_table = [0u8; 16];
        hash_key_table.copy_from_slice(&buf[12..28]);
        let mut cargo = [Item::empty(); MAX_CARGO];
        for (i, it) in cargo.iter_mut().enumerate() {
            *it = decode_item(&buf[872 + i * 8..872 + (i + 1) * 8]);
        }
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        account_name.copy_from_slice(&buf[1900..1916]);
        let mut keys = [0u8; 12];
        keys.copy_from_slice(&buf[1916..1928]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            hash_key_table,
            unknow_28: rd_i32(buf, 28),
            sel: decode_sel_char(&buf[32..872]),
            cargo,
            coin: rd_i32(buf, 1896),
            account_name,
            keys,
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_DBCNFAccountLogin", out, SZ_CNF_ACCOUNT_LOGIN)?;
        out[..SZ_CNF_ACCOUNT_LOGIN].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_CNF_ACCOUNT_LOGIN as u16;
        hdr.encode(out);
        out[12..28].copy_from_slice(&self.hash_key_table);
        wr_i32(out, 28, self.unknow_28);
        encode_sel_char(&self.sel, &mut out[32..872]);
        for (i, it) in self.cargo.iter().enumerate() {
            encode_item(it, &mut out[872 + i * 8..872 + (i + 1) * 8]);
        }
        wr_i32(out, 1896, self.coin);
        out[1900..1916].copy_from_slice(&self.account_name);
        out[1916..1928].copy_from_slice(&self.keys);
        Ok(SZ_CNF_ACCOUNT_LOGIN)
    }
}

/// `MSG_CharacterLogin` (`36` B, `_MSG_DBCharacterLogin` = `0x0804`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgCharacterLogin {
    pub header: MsgHeader,
    pub slot: i32,
    pub force: i32,
    pub secret_code: [u8; 16],
}

impl MsgCharacterLogin {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_CharacterLogin", buf, SZ_CHARACTER_LOGIN)?;
        let mut secret_code = [0u8; 16];
        secret_code.copy_from_slice(&buf[20..36]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            slot: rd_i32(buf, 12),
            force: rd_i32(buf, 16),
            secret_code,
        })
    }
}

/// `MSG_CNFCharacterLogin` (`2632` B, `_MSG_DBCNFCharacterLogin` = `0x0417`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgCnfCharacterLogin {
    pub header: MsgHeader,
    pub pos_x: i16,
    pub pos_y: i16,
    pub mob: Mob,
    pub slot: u16,
    pub client_id: u16,
    pub weather: u16,
    pub short_skill: [u8; 16],
    pub unk: [u8; 2],
    pub unk2: [u8; 765],
    pub affect: [Affect; MAX_AFFECT],
    pub mob_extra: MobExtra,
    pub donate: i32,
}

impl MsgCnfCharacterLogin {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_CNFCharacterLogin", buf, SZ_CNF_CHARACTER_LOGIN)?;
        let mut short_skill = [0u8; 16];
        short_skill.copy_from_slice(&buf[1046..1062]);
        let unk = [buf[1062], buf[1063]];
        let mut unk2 = [0u8; 765];
        unk2.copy_from_slice(&buf[1064..1829]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            pos_x: rd_i16(buf, 12),
            pos_y: rd_i16(buf, 14),
            mob: decode_mob(&buf[16..16 + MOB_SIZE]),
            slot: rd_u16(buf, 1040),
            client_id: rd_u16(buf, 1042),
            weather: rd_u16(buf, 1044),
            short_skill,
            unk,
            unk2,
            affect: decode_affects(&buf[1832..2088]),
            mob_extra: decode_mob_extra(&buf[2088..2088 + MOBEXTRA_SIZE]),
            donate: rd_i32(buf, 2624),
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_CNFCharacterLogin", out, SZ_CNF_CHARACTER_LOGIN)?;
        out[..SZ_CNF_CHARACTER_LOGIN].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_CNF_CHARACTER_LOGIN as u16;
        hdr.encode(out);
        wr_i16(out, 12, self.pos_x);
        wr_i16(out, 14, self.pos_y);
        encode_mob(&self.mob, &mut out[16..16 + MOB_SIZE]);
        wr_u16(out, 1040, self.slot);
        wr_u16(out, 1042, self.client_id);
        wr_u16(out, 1044, self.weather);
        out[1046..1062].copy_from_slice(&self.short_skill);
        out[1062..1064].copy_from_slice(&self.unk);
        out[1064..1829].copy_from_slice(&self.unk2);
        encode_affects(&self.affect, &mut out[1832..2088]);
        encode_mob_extra(&self.mob_extra, &mut out[2088..2088 + MOBEXTRA_SIZE]);
        wr_i32(out, 2624, self.donate);
        Ok(SZ_CNF_CHARACTER_LOGIN)
    }
}
