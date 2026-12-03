//! Exact length-checked wire codecs and opcodes for Slice 19 (`handlers/social/_MSG_MessageWhisper.cpp`).

use crate::packets::write_header;
pub use crate::tables::db_message_tables::{
    FLAG_CLIENT2GAME, FLAG_GAME2CLIENT, FLAG_GAME2DB, MSG_DB_NOTICE_OPCODE, MSG_GUILD_ALLY_OPCODE,
    MSG_MAGIC_TRUMPET_OPCODE, MSG_WAR_OPCODE,
};
pub use crate::tables::spawn_tables::MSG_GUILD_INFO_OPCODE;
pub use crate::tables::{ACCOUNTNAME_LENGTH, CHAT_LENGTH, MESSAGE_LENGTH, MSG_PK_INFO_OPCODE, NAME_LENGTH};

/// Maximum PIN code wire length (`MAX_PIN_LENGTH`).
pub const MAX_PIN_LENGTH: usize = 37;

/// Opcode for `_MSG_MessageWhisper` (`52 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME`).
pub const MSG_MESSAGE_WHISPER_OPCODE: i16 = 52 | FLAG_GAME2CLIENT | FLAG_CLIENT2GAME;
/// Opcode for `_MSG_DBServerChange` (`20 | FLAG_GAME2DB`).
pub const MSG_DB_SERVER_CHANGE_OPCODE: i16 = 20 | FLAG_GAME2DB;
/// Opcode for `_MSG_DBActivatePinCode` (`22 | FLAG_GAME2DB`).
pub const MSG_DB_ACTIVATE_PIN_CODE_OPCODE: i16 = 22 | FLAG_GAME2DB;
/// Opcode for `_MSG_DBPrimaryAccount` (`23 | FLAG_GAME2DB`).
pub const MSG_DB_PRIMARY_ACCOUNT_OPCODE: i16 = 23 | FLAG_GAME2DB;
/// Opcode for `_MSG_DBBugReport` (`40 | FLAG_GAME2DB`).
pub const MSG_DB_BUG_REPORT_OPCODE: i16 = 40 | FLAG_GAME2DB;

/// Exact C++ wire sizes (`legacy_tmsrv_slice19_bench --sizes`).
pub const MSG_MESSAGE_WHISPER_SIZE: usize = 160;
pub const MSG_DB_SERVER_CHANGE_SIZE: usize = 20;
pub const MSG_MAGIC_TRUMPET_SIZE: usize = 160;
pub const MSG_DB_BUG_REPORT_SIZE: usize = 184;
pub const MSG_DB_ACTIVATE_PIN_CODE_SIZE: usize = 104;
pub const MSG_DB_NOTICE_SIZE: usize = 108;
pub const MSG_DB_PRIMARY_ACCOUNT_SIZE: usize = 32;

#[inline]
fn wr_u16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i32(buf: &mut [u8], off: usize, v: i32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn copy_trunc(dst: &mut [u8], src: &[u8]) {
    let n = src
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(src.len())
        .min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
}

/// Decoded `MSG_MessageWhisper` (`160B`: `MobName@12..28`, `String@28..156`, `Color@156..158`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgMessageWhisperWire {
    pub id: i16,
    pub mob_name: [u8; NAME_LENGTH],
    pub text: [u8; CHAT_LENGTH],
    pub color: u16,
}

impl MsgMessageWhisperWire {
    /// Decodes a `160`-byte `MSG_MessageWhisper` wire frame (enforces `mob_name[15] = 0` & `text[127] = 0`).
    #[must_use]
    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < MSG_MESSAGE_WHISPER_SIZE {
            return None;
        }
        let mut mob_name = [0u8; NAME_LENGTH];
        mob_name.copy_from_slice(&raw[12..28]);
        mob_name[NAME_LENGTH - 1] = 0;
        let mut text = [0u8; CHAT_LENGTH];
        text.copy_from_slice(&raw[28..156]);
        text[CHAT_LENGTH - 1] = 0;
        Some(Self {
            id: i16::from_le_bytes([raw[6], raw[7]]),
            mob_name,
            text,
            color: u16::from_le_bytes([raw[156], raw[157]]),
        })
    }

    /// Encodes `self` into canonical `160`-byte wire layout with `tick`.
    #[must_use]
    pub fn encode(&self, tick: u32) -> [u8; MSG_MESSAGE_WHISPER_SIZE] {
        let mut out = [0u8; MSG_MESSAGE_WHISPER_SIZE];
        write_header(
            &mut out,
            MSG_MESSAGE_WHISPER_SIZE as u16,
            MSG_MESSAGE_WHISPER_OPCODE,
            self.id,
            tick,
        );
        out[12..28].copy_from_slice(&self.mob_name);
        out[28..156].copy_from_slice(&self.text);
        wr_u16(&mut out, 156, self.color);
        out
    }
}

/// Encodes `MSG_DBServerChange` (`20B`: `NewServerID@12`, `Slot@16`).
#[must_use]
pub fn encode_db_server_change(id: i16, tick: u32, new_server_id: i32, slot: i32) -> [u8; MSG_DB_SERVER_CHANGE_SIZE] {
    let mut out = [0u8; MSG_DB_SERVER_CHANGE_SIZE];
    write_header(
        &mut out,
        MSG_DB_SERVER_CHANGE_SIZE as u16,
        MSG_DB_SERVER_CHANGE_OPCODE,
        id,
        tick,
    );
    wr_i32(&mut out, 12, new_server_id);
    wr_i32(&mut out, 16, slot);
    out
}

/// Encodes `MSG_MagicTrumpet` (`160B`) writing up to `NAME_LENGTH + 110 = 126` bytes from `MobName@12`.
#[must_use]
pub fn encode_magic_trumpet(tick: u32, combined_text: &[u8]) -> [u8; MSG_MAGIC_TRUMPET_SIZE] {
    let mut out = [0u8; MSG_MAGIC_TRUMPET_SIZE];
    write_header(
        &mut out,
        MSG_MAGIC_TRUMPET_SIZE as u16,
        MSG_MAGIC_TRUMPET_OPCODE,
        0,
        tick,
    );
    let max_bytes = NAME_LENGTH + 110;
    let n = combined_text.len().min(max_bytes);
    out[12..12 + n].copy_from_slice(&combined_text[..n]);
    out[12 + max_bytes] = 0;
    out
}

/// Encodes `MSG_DBBugReport` (`184B`: `Acc@12`, `Mob@28`, `Srv@44`, `X@48`, `Y@52`, `Text@56`).
#[must_use]
pub fn encode_db_bug_report(
    id: i16,
    tick: u32,
    acc: &[u8],
    mob: &[u8],
    server: i32,
    pos: (i32, i32),
    text: &[u8],
) -> [u8; MSG_DB_BUG_REPORT_SIZE] {
    let mut out = [0u8; MSG_DB_BUG_REPORT_SIZE];
    write_header(
        &mut out,
        MSG_DB_BUG_REPORT_SIZE as u16,
        MSG_DB_BUG_REPORT_OPCODE,
        id,
        tick,
    );
    copy_trunc(&mut out[12..28], acc);
    copy_trunc(&mut out[28..44], mob);
    wr_i32(&mut out, 44, server);
    wr_i32(&mut out, 48, pos.0);
    wr_i32(&mut out, 52, pos.1);
    let tn = text.len().min(CHAT_LENGTH - 1);
    out[56..56 + tn].copy_from_slice(&text[..tn]);
    out
}

/// Encodes `MSG_DBActivatePinCode` (`104B`: `Pin@12`, `Acc@49`, `Mob@65`, `Mac@84`, `IP@100`).
#[must_use]
pub fn encode_db_activate_pin_code(
    id: i16,
    tick: u32,
    pin: &[u8],
    acc: &[u8],
    mob: &[u8],
    mac: &[i32; 4],
    ip: u32,
) -> [u8; MSG_DB_ACTIVATE_PIN_CODE_SIZE] {
    let mut out = [0u8; MSG_DB_ACTIVATE_PIN_CODE_SIZE];
    write_header(
        &mut out,
        MSG_DB_ACTIVATE_PIN_CODE_SIZE as u16,
        MSG_DB_ACTIVATE_PIN_CODE_OPCODE,
        id,
        tick,
    );
    copy_trunc(&mut out[12..12 + MAX_PIN_LENGTH], pin);
    out[49..65].copy_from_slice(&acc[..ACCOUNTNAME_LENGTH.min(acc.len())]);
    out[65..81].copy_from_slice(&mob[..NAME_LENGTH.min(mob.len())]);
    for (i, &w) in mac.iter().enumerate() {
        wr_i32(&mut out, 84 + i * 4, w);
    }
    wr_u32(&mut out, 100, ip);
    out
}

/// Encodes `MSG_DBNotice` (`108B`: `String@12`).
#[must_use]
pub fn encode_db_notice(tick: u32, text: &[u8]) -> [u8; MSG_DB_NOTICE_SIZE] {
    let mut out = [0u8; MSG_DB_NOTICE_SIZE];
    write_header(&mut out, MSG_DB_NOTICE_SIZE as u16, MSG_DB_NOTICE_OPCODE, 0, tick);
    let n = text.len().min(MESSAGE_LENGTH - 1);
    out[12..12 + n].copy_from_slice(&text[..n]);
    out
}

/// Encodes `MSG_DBPrimaryAccount` (`32B`: `Mac@12`, `IP@28`).
#[must_use]
pub fn encode_db_primary_account(id: i16, tick: u32, mac: &[i32; 4], ip: u32) -> [u8; MSG_DB_PRIMARY_ACCOUNT_SIZE] {
    let mut out = [0u8; MSG_DB_PRIMARY_ACCOUNT_SIZE];
    write_header(
        &mut out,
        MSG_DB_PRIMARY_ACCOUNT_SIZE as u16,
        MSG_DB_PRIMARY_ACCOUNT_OPCODE,
        id,
        tick,
    );
    for (i, &w) in mac.iter().enumerate() {
        wr_i32(&mut out, 12 + i * 4, w);
    }
    wr_u32(&mut out, 28, ip);
    out
}
