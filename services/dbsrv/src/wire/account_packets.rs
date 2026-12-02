//! Binary codecs for character create/delete/save/quit/secure/arch/new-account wire packets.

use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::account_types::{AccountInfo, Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra, encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, ItemHandoff};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, MOB_SIZE, MOBEXTRA_SIZE, NAME_LENGTH,
};

use super::{
    MAX_ITEM_HANDOFF, MsgHeader, WireError, decode_affects, encode_affects, encode_sel_char, ensure_len, rd_i32, wr_i32,
};

pub const SZ_CREATE_CHARACTER: usize = 36;
pub const SZ_CNF_NEW_CHARACTER: usize = 856;
pub const SZ_DELETE_CHARACTER: usize = 48;
pub const SZ_CNF_DELETE_CHARACTER: usize = 856;
pub const SZ_SAVE_MOB: usize = 3352;
pub const SZ_DB_SAVING_QUIT: usize = 32;
pub const SZ_ACCOUNT_SECURE: usize = 32;
pub const SZ_CREATE_ARCH_CHARACTER: usize = 40;
pub const SZ_NEW_ACCOUNT: usize = 236;

/// `MSG_CreateCharacter` (`36` B, `_MSG_DBCreateCharacter` = `0x0802`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgCreateCharacter {
    pub header: MsgHeader,
    pub slot: i32,
    pub mob_name: [u8; NAME_LENGTH],
    pub mob_class: i32,
}

impl MsgCreateCharacter {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_CreateCharacter", buf, SZ_CREATE_CHARACTER)?;
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&buf[16..32]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            slot: rd_i32(buf, 12),
            mob_name,
            mob_class: rd_i32(buf, 32),
        })
    }
}

/// `MSG_CNFNewCharacter` / `MSG_CNFDeleteCharacter` (`856` B, `SelChar @ 16`).
pub fn encode_cnf_sel_char(kind: i16, id: u16, sel: &SelChar, out: &mut [u8]) -> Result<usize, WireError> {
    ensure_len("MSG_CNFNewCharacter", out, SZ_CNF_NEW_CHARACTER)?;
    out[..SZ_CNF_NEW_CHARACTER].fill(0);
    MsgHeader::new(SZ_CNF_NEW_CHARACTER, kind, id).encode(out);
    encode_sel_char(sel, &mut out[16..16 + 840]);
    Ok(SZ_CNF_NEW_CHARACTER)
}

/// `MSG_DeleteCharacter` (`48` B, `_MSG_DBDeleteCharacter` = `0x0809`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDeleteCharacter {
    pub header: MsgHeader,
    pub slot: i32,
    pub mob_name: [u8; NAME_LENGTH],
    pub password: [u8; ACCOUNTPASS_LENGTH],
}

impl MsgDeleteCharacter {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_DeleteCharacter", buf, SZ_DELETE_CHARACTER)?;
        let mut mob_name = [0u8; NAME_LENGTH];
        let mut password = [0u8; ACCOUNTPASS_LENGTH];
        mob_name.copy_from_slice(&buf[16..32]);
        password.copy_from_slice(&buf[32..48]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            slot: rd_i32(buf, 12),
            mob_name,
            password,
        })
    }
}

/// Unified codec for `MSG_DBSaveMob` (`0x0807`) and `MSG_SavingQuit` (`0x0806`) — `3352` B.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgSaveMob {
    pub header: MsgHeader,
    pub slot: i32,
    pub mob: Mob,
    pub cargo: [Item; MAX_CARGO],
    pub coin: i32,
    pub short_skill: [u8; 16],
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
    pub export: i32,
    pub extra: MobExtra,
    pub affect: [Affect; MAX_AFFECT],
    pub donate: i32,
    pub handoff_count: i32,
    pub handoff: [ItemHandoff; MAX_ITEM_HANDOFF],
}

impl MsgSaveMob {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_DBSaveMob", buf, SZ_SAVE_MOB)?;
        let mut cargo = [Item::empty(); MAX_CARGO];
        for (i, it) in cargo.iter_mut().enumerate() {
            *it = decode_item(&buf[1040 + i * 8..1040 + (i + 1) * 8]);
        }
        let mut short_skill = [0u8; 16];
        short_skill.copy_from_slice(&buf[2068..2084]);
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        account_name.copy_from_slice(&buf[2084..2100]);
        let mut handoff = [ItemHandoff {
            from_account: [0; ACCOUNTNAME_LENGTH],
            from_char: 0,
            from_carry: 0,
            item: Item::empty(),
        }; MAX_ITEM_HANDOFF];
        for (i, h) in handoff.iter_mut().enumerate() {
            let base = 2904 + i * 28;
            h.from_account.copy_from_slice(&buf[base..base + 16]);
            h.from_carry = rd_i32(buf, base + 16);
            h.item = decode_item(&buf[base + 20..base + 28]);
        }
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            slot: rd_i32(buf, 12),
            mob: decode_mob(&buf[16..16 + MOB_SIZE]),
            cargo,
            coin: rd_i32(buf, 2064),
            short_skill,
            account_name,
            export: rd_i32(buf, 2100),
            extra: decode_mob_extra(&buf[2104..2104 + MOBEXTRA_SIZE]),
            affect: decode_affects(&buf[2640..2896]),
            donate: rd_i32(buf, 2896),
            handoff_count: rd_i32(buf, 2900),
            handoff,
        })
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        ensure_len("MSG_DBSaveMob", out, SZ_SAVE_MOB)?;
        out[..SZ_SAVE_MOB].fill(0);
        let mut hdr = self.header;
        hdr.size = SZ_SAVE_MOB as u16;
        hdr.encode(out);
        wr_i32(out, 12, self.slot);
        encode_mob(&self.mob, &mut out[16..16 + MOB_SIZE]);
        for (i, it) in self.cargo.iter().enumerate() {
            encode_item(it, &mut out[1040 + i * 8..1040 + (i + 1) * 8]);
        }
        wr_i32(out, 2064, self.coin);
        out[2068..2084].copy_from_slice(&self.short_skill);
        out[2084..2100].copy_from_slice(&self.account_name);
        wr_i32(out, 2100, self.export);
        encode_mob_extra(&self.extra, &mut out[2104..2104 + MOBEXTRA_SIZE]);
        encode_affects(&self.affect, &mut out[2640..2896]);
        wr_i32(out, 2896, self.donate);
        wr_i32(out, 2900, self.handoff_count);
        for (i, h) in self.handoff.iter().enumerate() {
            let base = 2904 + i * 28;
            out[base..base + 16].copy_from_slice(&h.from_account);
            wr_i32(out, base + 16, h.from_carry);
            encode_item(&h.item, &mut out[base + 20..base + 28]);
        }
        Ok(SZ_SAVE_MOB)
    }
}

/// `MSG_DBSavingQuit` (`32` B, `_MSG_DBSavingQuit` = `0x040A`).
pub fn encode_db_saving_quit(id: u16, account_name: &[u8; ACCOUNTNAME_LENGTH], mode: i32) -> Vec<u8> {
    let mut out = vec![0u8; SZ_DB_SAVING_QUIT];
    MsgHeader::new(SZ_DB_SAVING_QUIT, super::opcodes::DB_SAVING_QUIT, id).encode(&mut out);
    out[12..28].copy_from_slice(account_name);
    wr_i32(&mut out, 28, mode);
    out
}

/// `MSG_AccountSecure` (`32` B, `0x0FDE` / `0x0FDF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgAccountSecure {
    pub header: MsgHeader,
    pub numeric_token: [u8; 16],
    pub change_numeric: u8,
}

impl MsgAccountSecure {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_AccountSecure", buf, SZ_ACCOUNT_SECURE)?;
        let mut numeric_token = [0u8; 16];
        numeric_token.copy_from_slice(&buf[12..28]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            numeric_token,
            change_numeric: buf[28],
        })
    }
}

/// `MSG_DBCreateArchCharacter` (`40` B, `0x081F`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgDbCreateArchCharacter {
    pub header: MsgHeader,
    pub mob_name: [u8; NAME_LENGTH],
    pub mob_class: i32,
    pub mortal_face: i32,
    pub mortal_slot: i32,
}

impl MsgDbCreateArchCharacter {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_DBCreateArchCharacter", buf, SZ_CREATE_ARCH_CHARACTER)?;
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&buf[12..28]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            mob_name,
            mob_class: rd_i32(buf, 28),
            mortal_face: rd_i32(buf, 32),
            mortal_slot: rd_i32(buf, 36),
        })
    }
}

/// `MSG_NewAccount` (`236` B, `_MSG_DBNewAccount` = `0x0801`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgNewAccount {
    pub header: MsgHeader,
    pub info: AccountInfo,
    pub hue: i32,
}

impl MsgNewAccount {
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_NewAccount", buf, SZ_NEW_ACCOUNT)?;
        let mut info = AccountInfo {
            ssn1: rd_i32(buf, 12 + 56),
            ssn2: rd_i32(buf, 12 + 60),
            year: rd_i32(buf, 12 + 212),
            year_day: rd_i32(buf, 12 + 216),
            ..AccountInfo::default()
        };
        info.account_name.copy_from_slice(&buf[12..28]);
        info.account_pass.copy_from_slice(&buf[28..44]);
        info.real_name.copy_from_slice(&buf[44..68]);
        info.email.copy_from_slice(&buf[76..124]);
        info.telephone.copy_from_slice(&buf[124..140]);
        info.address.copy_from_slice(&buf[140..218]);
        info.numeric_token.copy_from_slice(&buf[218..224]);
        Ok(Self {
            header: MsgHeader::decode(buf)?,
            info,
            hue: rd_i32(buf, 232),
        })
    }
}
