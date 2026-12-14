//! Wire packet constants, header helpers, opcodes, and binary cursor primitives (`Basedef.h`).

pub mod account_packets;
pub mod admin_packets;
pub mod login_packets;
pub mod misc_packets;
pub mod opcodes;
pub mod world_packets;

/// Maximum guild zones per server (`MAX_GUILDZONE`).
pub const MAX_GUILDZONE: usize = 5;
/// Maximum trade item handoffs attached to a save packet (`MAX_ITEM_HANDOFF`).
pub const MAX_ITEM_HANDOFF: usize = 16;

use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, HEADER_SIZE, MAX_CARRY, MAX_EQUIP, MAX_SERVER, MOB_PER_ACCOUNT, NAME_LENGTH,
    account_codec::{decode_item, decode_score, encode_item, encode_score},
    account_types::SelChar,
    types::Affect,
};
use thiserror::Error;

/// TCP port listening for `TMSrv` game-server connections (`DB_PORT`).
pub const DB_PORT: u16 = 7514;
/// TCP port listening for Admin/NP connections (`ADMIN_PORT`).
pub const ADMIN_PORT: u16 = 8895;

/// Stream handshake magic expected on peer accept (`INITCODE`).
pub const INITCODE: u32 = dbsrv_core::protocol::INITCODE;

pub const FLAG_GAME2CLIENT: u16 = 0x0100;
pub const FLAG_CLIENT2GAME: u16 = 0x0200;
pub const FLAG_DB2GAME: u16 = 0x0400;
pub const FLAG_GAME2DB: u16 = 0x0800;
pub const FLAG_DB2NP: u16 = 0x1000;
pub const FLAG_NP2DB: u16 = 0x2000;
pub const FLAG_NEW: u16 = 0x4000;

/// Errors raised when decoding or encoding wire packets.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WireError {
    /// Received frame was shorter than required minimum packet size.
    #[error("packet {packet} truncated: expected >= {expected} bytes, got {actual}")]
    Truncated {
        packet: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Output buffer too small to encode packet.
    #[error("output buffer too small for {packet}: need {expected}, got {actual}")]
    BufferTooSmall {
        packet: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Core protocol error.
    #[error("protocol error: {0}")]
    Protocol(#[from] dbsrv_core::protocol::ProtocolError),
}

/// Common 12-byte packet header (`_MSG` / `MSG_STANDARD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MsgHeader {
    pub size: u16,
    pub key_word: u8,
    pub check_sum: u8,
    pub kind: i16,
    pub id: u16,
    pub client_tick: u32,
}

impl MsgHeader {
    /// Creates a new header for a packet of `size` bytes, `kind` opcode, and peer slot `id`.
    #[must_use]
    pub const fn new(size: usize, kind: i16, id: u16) -> Self {
        Self {
            size: size as u16,
            key_word: 0,
            check_sum: 0,
            kind,
            id,
            client_tick: 0,
        }
    }

    /// Decodes a 12-byte header from `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`WireError::Truncated`] when `buf.len() < 12`.
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        ensure_len("MSG_STANDARD", buf, HEADER_SIZE)?;
        Ok(Self {
            size: rd_u16(buf, 0),
            key_word: buf[2],
            check_sum: buf[3],
            kind: rd_i16(buf, 4),
            id: rd_u16(buf, 6),
            client_tick: rd_u32(buf, 8),
        })
    }

    /// Writes the 12-byte header at the beginning of `out`.
    pub fn encode(&self, out: &mut [u8]) {
        wr_u16(out, 0, self.size);
        out[2] = self.key_word;
        out[3] = self.check_sum;
        wr_i16(out, 4, self.kind);
        wr_u16(out, 6, self.id);
        wr_u32(out, 8, self.client_tick);
    }
}

pub(crate) fn ensure_len(packet: &'static str, buf: &[u8], expected: usize) -> Result<(), WireError> {
    if buf.len() < expected {
        return Err(WireError::Truncated {
            packet,
            expected,
            actual: buf.len(),
        });
    }
    Ok(())
}

pub(crate) fn rd_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}
pub(crate) fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
pub(crate) fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
pub(crate) fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
pub(crate) fn rd_i64(b: &[u8], off: usize) -> i64 {
    i64::from_le_bytes(b[off..off + 8].try_into().unwrap_or([0; 8]))
}
pub(crate) fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
pub(crate) fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
pub(crate) fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
pub(crate) fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
pub(crate) fn wr_i64(b: &mut [u8], off: usize, v: i64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

/// Extracts bytes up to the first NUL byte.
#[must_use]
pub fn read_cstr_bytes(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

/// Extracts lossy UTF-8 string up to the first NUL byte.
#[must_use]
pub fn read_cstr(buf: &[u8]) -> String {
    String::from_utf8_lossy(read_cstr_bytes(buf)).into_owned()
}

/// Copies up to `dst.len() - 1` bytes into NUL-padded `dst` (matching DBSrv `strncpy` + terminator).
pub fn write_cstr<const N: usize>(src: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    if N == 0 {
        return out;
    }
    let clean = read_cstr_bytes(src);
    let n = clean.len().min(N - 1);
    out[..n].copy_from_slice(&clean[..n]);
    out
}

/// Copies up to 6 bytes into `NumericToken[6]` (matching WYD `strncpy(..., 6)` where 6-digit
/// numeric passwords occupy all 6 bytes with zero-padding for shorter 4-5 digit codes).
#[must_use]
pub fn write_numeric_token(src: &[u8]) -> [u8; 6] {
    let mut out = [0u8; 6];
    let clean = read_cstr_bytes(src);
    let n = clean.len().min(6);
    out[..n].copy_from_slice(&clean[..n]);
    out
}

/// Uppercases ASCII bytes into a NUL-padded fixed array of length `N`.
#[must_use]
pub fn write_upper_cstr<const N: usize>(src: &[u8]) -> [u8; N] {
    let mut out = write_cstr::<N>(src);
    for b in &mut out {
        if *b == 0 {
            break;
        }
        *b = b.to_ascii_uppercase();
    }
    out
}

/// Builds a `MSG_STANDARD` (12 B), `MSG_STANDARDPARM` (16 B), `MSG_STANDARDPARM2` (20 B), or
/// `MSG_STANDARDPARM3` (24 B) packet directly.
#[must_use]
pub fn encode_signal(kind: i16, id: u16, parms: &[i32]) -> Vec<u8> {
    let size = HEADER_SIZE + parms.len() * 4;
    let mut out = vec![0u8; size];
    MsgHeader::new(size, kind, id).encode(&mut out);
    for (idx, &val) in parms.iter().enumerate() {
        wr_i32(&mut out, HEADER_SIZE + idx * 4, val);
    }
    out
}

/// Decodes a `STRUCT_SELCHAR` (`840` bytes) slice.
pub(crate) fn decode_sel_char(b: &[u8]) -> SelChar {
    let mut sel = SelChar::default();
    for s in 0..MOB_PER_ACCOUNT {
        sel.home_town_x[s] = rd_i16(b, s * 2);
        sel.home_town_y[s] = rd_i16(b, 8 + s * 2);
        sel.mob_name[s].copy_from_slice(&b[16 + s * NAME_LENGTH..16 + (s + 1) * NAME_LENGTH]);
        sel.score[s] = decode_score(&b[80 + s * 48..80 + (s + 1) * 48]);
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

/// Encodes a `STRUCT_SELCHAR` (`840` bytes) into `b`.
pub(crate) fn encode_sel_char(sel: &SelChar, b: &mut [u8]) {
    b[..840].fill(0);
    for s in 0..MOB_PER_ACCOUNT {
        wr_i16(b, s * 2, sel.home_town_x[s]);
        wr_i16(b, 8 + s * 2, sel.home_town_y[s]);
        b[16 + s * NAME_LENGTH..16 + (s + 1) * NAME_LENGTH].copy_from_slice(&sel.mob_name[s]);
        encode_score(&sel.score[s], &mut b[80 + s * 48..80 + (s + 1) * 48]);
        for (e, item) in sel.equip[s].iter().enumerate() {
            let off = 272 + (s * MAX_EQUIP + e) * 8;
            encode_item(item, &mut b[off..off + 8]);
        }
        wr_u16(b, 784 + s * 2, sel.guild[s]);
        wr_i32(b, 792 + s * 4, sel.coin[s]);
        wr_i64(b, 808 + s * 8, sel.exp[s]);
    }
}

pub(crate) fn decode_affects(b: &[u8]) -> [Affect; dbsrv_core::protocol::MAX_AFFECT] {
    let mut out = [Affect::default(); dbsrv_core::protocol::MAX_AFFECT];
    for (i, a) in out.iter_mut().enumerate() {
        let p = i * 8;
        a.kind = b[p];
        a.level = b[p + 1];
        a.value = rd_u16(b, p + 2);
        a.time = rd_u32(b, p + 4);
    }
    out
}

pub(crate) fn encode_affects(affects: &[Affect; dbsrv_core::protocol::MAX_AFFECT], b: &mut [u8]) {
    for (i, a) in affects.iter().enumerate() {
        let p = i * 8;
        b[p] = a.kind;
        b[p + 1] = a.level;
        wr_u16(b, p + 2, a.value);
        wr_u32(b, p + 4, a.time);
    }
}

pub const _KEEP_ALIVE_IMPORTS: usize = ACCOUNTNAME_LENGTH + MAX_CARRY + MAX_GUILDZONE + MAX_SERVER;
