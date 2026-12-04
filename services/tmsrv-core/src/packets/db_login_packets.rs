//! Length-validated codecs for account login and character login packets (`Basedef.h`).

use dbsrv_core::protocol::account_codec::{decode_item, decode_score, encode_item, encode_score};
use dbsrv_core::protocol::account_types::{Mob, MobExtra, SelChar};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra, encode_mob};
use dbsrv_core::protocol::types::{Affect, Item};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_EQUIP, MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE, NAME_LENGTH,
    SCORE_SIZE,
};

use super::db_packets::{decode_affects_wire, decode_header, rd_i16, rd_i32, rd_i64, rd_u16};
use super::{wr_i16, wr_i32, wr_i64, wr_u16, write_header};

pub const MSG_DB_CNF_ACCOUNT_LOGIN_SIZE: usize = 1928;
pub const MSG_CNF_CHARACTER_LOGIN_SIZE: usize = 2632;
pub const MSG_CNF_CLIENT_CHARACTER_LOGIN_SIZE: usize = 1712;
pub const MSG_CNF_NEW_CHARACTER_SIZE: usize = 856;
pub const MSG_CNF_DELETE_CHARACTER_SIZE: usize = 856;
pub const SEL_CHAR_SIZE: usize = 840;

/// Decodes a `STRUCT_SELCHAR` (`840` bytes).
#[must_use]
pub fn decode_sel_char(b: &[u8]) -> SelChar {
    let mut sel = SelChar::default();
    if b.len() < SEL_CHAR_SIZE {
        return sel;
    }
    for s in 0..MOB_PER_ACCOUNT {
        sel.home_town_x[s] = rd_i16(b, s * 2);
        sel.home_town_y[s] = rd_i16(b, 8 + s * 2);
        sel.mob_name[s].copy_from_slice(&b[16 + s * NAME_LENGTH..16 + (s + 1) * NAME_LENGTH]);
        sel.score[s] = decode_score(&b[80 + s * SCORE_SIZE..80 + (s + 1) * SCORE_SIZE]);
        for (e, slot) in sel.equip[s].iter_mut().enumerate() {
            let off = 272 + (s * MAX_EQUIP + e) * 8;
            *slot = decode_item(&b[off..off + 8]);
        }
        sel.guild[s] = rd_u16(b, 784 + s * 2);
        sel.coin[s] = rd_i32(b, 792 + s * 4);
        sel.exp[s] = rd_i64(b, 808 + s * 8);
    }
    sel
}

/// Encodes `STRUCT_SELCHAR` (`840` bytes).
pub fn encode_sel_char(sel: &SelChar, b: &mut [u8]) {
    b[..SEL_CHAR_SIZE].fill(0);
    for s in 0..MOB_PER_ACCOUNT {
        wr_i16(b, s * 2, sel.home_town_x[s]);
        wr_i16(b, 8 + s * 2, sel.home_town_y[s]);
        b[16 + s * NAME_LENGTH..16 + (s + 1) * NAME_LENGTH].copy_from_slice(&sel.mob_name[s]);
        encode_score(&sel.score[s], &mut b[80 + s * SCORE_SIZE..80 + (s + 1) * SCORE_SIZE]);
        for (e, item) in sel.equip[s].iter().enumerate() {
            let off = 272 + (s * MAX_EQUIP + e) * 8;
            encode_item(item, &mut b[off..off + 8]);
        }
        wr_u16(b, 784 + s * 2, sel.guild[s]);
        wr_i32(b, 792 + s * 4, sel.coin[s]);
        wr_i64(b, 808 + s * 8, sel.exp[s]);
    }
}

/// Decoded `MSG_DBCNFAccountLogin` (`1928` B, `0x0416`).
#[derive(Debug, Clone)]
pub struct DbCnfAccountLogin {
    pub sel: SelChar,
    pub cargo: [Item; MAX_CARGO],
    pub coin: i32,
    pub account_name: [u8; ACCOUNTNAME_LENGTH],
}

impl DbCnfAccountLogin {
    /// Decodes from a `>= 1928` B slice.
    #[must_use]
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < MSG_DB_CNF_ACCOUNT_LOGIN_SIZE {
            return None;
        }
        let mut cargo = [Item::empty(); MAX_CARGO];
        for (i, it) in cargo.iter_mut().enumerate() {
            *it = decode_item(&buf[872 + i * 8..872 + (i + 1) * 8]);
        }
        let mut account_name = [0u8; ACCOUNTNAME_LENGTH];
        account_name.copy_from_slice(&buf[1900..1916]);
        Some(Self {
            sel: decode_sel_char(&buf[32..872]),
            cargo,
            coin: rd_i32(buf, 1896),
            account_name,
        })
    }

    /// Re-encodes for forwarding as `_MSG_CNFAccountLogin` (`1928` B) preserving header/hash/keys.
    #[must_use]
    pub fn encode_forward(&self, orig: &[u8], new_type: i16, new_id: i16, tick: u32) -> Vec<u8> {
        let mut out = vec![0u8; MSG_DB_CNF_ACCOUNT_LOGIN_SIZE];
        out.copy_from_slice(&orig[..MSG_DB_CNF_ACCOUNT_LOGIN_SIZE]);
        write_header(&mut out, MSG_DB_CNF_ACCOUNT_LOGIN_SIZE as u16, new_type, new_id, tick);
        for (i, it) in self.cargo.iter().enumerate() {
            encode_item(it, &mut out[872 + i * 8..872 + (i + 1) * 8]);
        }
        out
    }
}

/// Decoded `MSG_CNFCharacterLogin` (`2632` B, `0x0417`).
#[derive(Debug, Clone)]
pub struct DbCnfCharacterLogin {
    pub pos_x: i16,
    pub pos_y: i16,
    pub mob: Mob,
    pub slot: u16,
    pub client_id: u16,
    pub weather: u16,
    pub short_skill: [u8; 16],
    pub affect: [Affect; MAX_AFFECT],
    pub mob_extra: MobExtra,
    pub donate: i32,
}

impl DbCnfCharacterLogin {
    /// Decodes from a `>= 2632` B slice.
    #[must_use]
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < MSG_CNF_CHARACTER_LOGIN_SIZE {
            return None;
        }
        let _ = decode_header(buf)?;
        let mut short_skill = [0u8; 16];
        short_skill.copy_from_slice(&buf[1046..1062]);
        Some(Self {
            pos_x: rd_i16(buf, 12),
            pos_y: rd_i16(buf, 14),
            mob: decode_mob(&buf[16..16 + MOB_SIZE]),
            slot: rd_u16(buf, 1040),
            client_id: rd_u16(buf, 1042),
            weather: rd_u16(buf, 1044),
            short_skill,
            affect: decode_affects_wire(&buf[1832..2088]),
            mob_extra: decode_mob_extra(&buf[2088..2088 + MOBEXTRA_SIZE]),
            donate: rd_i32(buf, 2624),
        })
    }
}

/// Encodes client-bound `MSG_CNFClientCharacterLogin` (`1712` B, `0x0114`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_cnf_client_character_login(
    id: i16,
    tick: u32,
    pos_x: i16,
    pos_y: i16,
    mob: &Mob,
    slot: u16,
    client_id: u16,
    weather: u16,
    short_skill: &[u8; 16],
) -> Vec<u8> {
    let mut out = vec![0u8; MSG_CNF_CLIENT_CHARACTER_LOGIN_SIZE];
    write_header(
        &mut out,
        MSG_CNF_CLIENT_CHARACTER_LOGIN_SIZE as u16,
        crate::tables::db_message_tables::MSG_CNF_CHARACTER_LOGIN_OPCODE,
        id,
        tick,
    );
    wr_i16(&mut out, 12, pos_x);
    wr_i16(&mut out, 14, pos_y);
    encode_mob(mob, &mut out[16..16 + MOB_SIZE]);
    wr_u16(&mut out, 1040, slot);
    wr_u16(&mut out, 1042, client_id);
    wr_u16(&mut out, 1044, weather);
    out[1046..1062].copy_from_slice(short_skill);
    out
}
