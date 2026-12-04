//! Safe command parser, zero-alloc stack formatter, and token helpers for Slice 25 (`imple.cpp`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::Item;

use crate::loaders::config::GameConfig;
use crate::loaders::parse_c_int_bytes;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::NAME_LENGTH;

/// Zero-copy token parse result over `raw_cmd[1..]` replacing uninitialized C++ stack arrays.
#[derive(Debug, Clone, Default)]
pub struct ParsedImpleCmd<'a> {
    pub tokens: [&'a [u8]; 9],
    pub ival: [u32; 9],
    pub dval2: i64,
}

impl<'a> ParsedImpleCmd<'a> {
    #[inline]
    #[must_use]
    pub fn cmd(&self) -> &'a [u8] {
        self.tokens[0]
    }

    #[inline]
    #[must_use]
    pub fn sval1(&self) -> &'a [u8] {
        self.tokens[1]
    }
}

/// Zero-allocation stack byte buffer for formatted GM toast and log strings.
pub(crate) struct StackFmt {
    pub buf: [u8; 256],
    pub len: usize,
}

impl StackFmt {
    #[inline]
    pub fn new() -> Self {
        Self {
            buf: [0u8; 256],
            len: 0,
        }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for StackFmt {
    #[inline]
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let rem = self.buf.len() - self.len;
        let cp = s.len().min(rem);
        self.buf[self.len..self.len + cp].copy_from_slice(&s.as_bytes()[..cp]);
        self.len += cp;
        Ok(())
    }
}

#[inline]
pub(crate) fn copy_token_name_16(tok: &[u8], replace_underbar: bool) -> [u8; NAME_LENGTH] {
    let mut out = [0u8; NAME_LENGTH];
    let n = tok.len().min(NAME_LENGTH - 1);
    out[..n].copy_from_slice(&tok[..n]);
    if replace_underbar {
        for b in &mut out[..n] {
            if *b == b'_' {
                *b = b' ';
            }
        }
    }
    out
}

/// Parses C `sscanf(tok, "%llu", ...)` into signed 64-bit representation.
#[must_use]
pub fn parse_c_u64_bytes(mut s: &[u8]) -> i64 {
    while let Some((&b, rest)) = s.split_first() {
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            s = rest;
        } else {
            break;
        }
    }
    let mut neg = false;
    if let Some(&sign) = s.first() {
        if sign == b'-' {
            neg = true;
            s = &s[1..];
        } else if sign == b'+' {
            s = &s[1..];
        }
    }
    let mut val = 0u64;
    for &b in s {
        if !b.is_ascii_digit() {
            break;
        }
        val = val.wrapping_mul(10).wrapping_add(u64::from(b - b'0'));
    }
    if neg { val.wrapping_neg() as i64 } else { val as i64 }
}

/// Tokenizes `raw[1..]` safely into 9 zero-copy slice tokens (`cmd`, `sval1..=sval8`),
/// reproducing C++ `sscanf(str + 1, "%s ...", ...)` without buffer overflows or uninitialized memory.
#[must_use]
pub fn parse_imple_cmd(raw: &[u8]) -> ParsedImpleCmd<'_> {
    let mut out = ParsedImpleCmd::default();
    let tail = cstr_bytes(raw.get(1..).unwrap_or(&[]));
    let mut i = 0usize;
    let mut tok_idx = 0usize;
    while i < tail.len() && tok_idx < 9 {
        while i < tail.len() && matches!(tail[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        if i >= tail.len() {
            break;
        }
        let start = i;
        while i < tail.len() && !matches!(tail[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        let tok = &tail[start..i];
        let trimmed = &tok[..tok.len().min(127)];
        out.tokens[tok_idx] = trimmed;
        if tok_idx >= 1 {
            out.ival[tok_idx] = parse_c_int_bytes(trimmed) as u32;
            if tok_idx == 2 {
                out.dval2 = parse_c_u64_bytes(trimmed);
            }
        }
        tok_idx += 1;
    }
    out
}

#[inline]
pub(crate) fn format_ev_msg(cfg: &GameConfig, with_double: Option<i32>) -> StackFmt {
    let mut s = StackFmt::new();
    if let Some(dbl) = with_double {
        let _ = write!(
            s,
            "item:{} index:{}-{}({}) rate:1/{} [I:{} D:{} O:{}] {}",
            cfg.ev_item,
            cfg.ev_start_index,
            cfg.ev_end_index,
            cfg.ev_current_index,
            cfg.ev_rate,
            cfg.ev_index,
            cfg.ev_delete,
            cfg.ev_on,
            dbl
        );
    } else {
        let _ = write!(
            s,
            "item:{} index:{}-{}({}) rate:1/{} [I:{} D:{} O:{} N:{}]",
            cfg.ev_item,
            cfg.ev_start_index,
            cfg.ev_end_index,
            cfg.ev_current_index,
            cfg.ev_rate,
            cfg.ev_index,
            cfg.ev_delete,
            cfg.ev_on,
            cfg.ev_notice
        );
    }
    s
}

#[inline]
pub(crate) fn format_set_item_log(mob_name: &[u8], kind: &str, it: &Item) -> StackFmt {
    let mut s = StackFmt::new();
    let name = String::from_utf8_lossy(cstr_bytes(mob_name));
    let _ = write!(
        s,
        "{name} - {kind} [{} {}:{}:{}:{}:{}:{}]",
        it.index,
        it.effects[0].effect,
        it.effects[0].value,
        it.effects[1].effect,
        it.effects[1].value,
        it.effects[2].effect,
        it.effects[2].value,
    );
    s
}
