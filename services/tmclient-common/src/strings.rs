//! Text validation, CP1252-preserving chat line wrapping, and curse filtering (`Basedef.cpp`).
//!
//! All string functions operate on raw byte slices (`&[u8]`) rather than requiring UTF-8,
//! preserving legacy Windows-1252 / DBCS two-byte lead-byte behavior identically.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::strings::{
//!     check_guild_name, check_valid_string, underbar_to_space, wrap_chat_text_into,
//! };
//!
//! assert_eq!(check_valid_string(b"Noskan-01"), 1);
//! assert_eq!(check_valid_string(b"ab"), 0);
//! assert_eq!(check_guild_name(b"DerustBR", false), 1);
//! assert_eq!(check_guild_name(b"Bad Name", false), 0);
//!
//! let mut buf = *b"King_Arthur\0";
//! underbar_to_space(&mut buf);
//! assert_eq!(&buf, b"King Arthur\0");
//!
//! let mut lines = [[0u8; 128]; 4];
//! let n = wrap_chat_text_into(b"Hello world from Rust", 12, &mut lines);
//! assert_eq!(n, 2);
//! ```

use crate::types::CurseRule;

/// Returns the subslice before the first `NUL` (`0`) byte, or the entire slice if none exists.
#[inline]
pub fn c_str_bytes(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

/// Replaces `'_'` (`0x5F`) with `' '` (`0x20`) up to the first `NUL` byte (`BASE_UnderBarToSpace`).
pub fn underbar_to_space(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        if *b == 0 {
            break;
        }
        if *b == b'_' {
            *b = b' ';
        }
    }
}

/// Checks whether byte index `target` lands on a clean character boundary under
/// legacy two-byte signed-lead-byte rules (`IsClearString`).
pub fn is_clear_string(buf: &[u8], target: i32) -> i32 {
    let s = c_str_bytes(buf);
    let len = s.len() as i32;
    let mut pos: i32 = 0;
    while pos < len {
        let ch = s[pos as usize] as i8;
        if ch >= 0 {
            if pos >= target {
                return 1;
            }
        } else {
            if pos == target {
                return 0;
            }
            if pos == target + 1 {
                return 1;
            }
            pos += 1;
        }
        pos += 1;
    }
    1
}

/// Single-byte ANSI (Windows-1252) equivalent of `IsClearString2` (`CharNext`/`CharPrev`).
pub fn is_clear_string2_ansi(buf: &[u8], target: usize) -> i32 {
    let s = c_str_bytes(buf);
    if target > s.len() {
        return 1;
    }
    let next_right = if target < s.len() { target + 1 } else { target };
    let prev = next_right.saturating_sub(1);
    let n_len = next_right - target;
    let n_len2 = next_right - prev;

    if n_len == 1 && n_len2 == 2 {
        return 0;
    }
    if n_len != 2 || n_len2 != 1 {
        return 1;
    }
    0
}

/// Validates character/account names (`4..=15` bytes, ASCII alphanumeric/`'-'` or paired high bytes).
pub fn check_valid_string(buf: &[u8]) -> i8 {
    let s = c_str_bytes(buf);
    let size = s.len();
    if !(4..16).contains(&size) {
        return 0;
    }

    let mut j = 0usize;
    while j < size {
        let x = s[j] as i8;
        if x < 0 {
            j += 1;
            if j >= size || s[j] == 0 {
                return 0;
            }
        } else {
            let b = s[j];
            if !b.is_ascii_lowercase() && !b.is_ascii_uppercase() && !b.is_ascii_digit() && b != b'-' {
                return 0;
            }
        }
        j += 1;
    }

    1
}

/// Chat string validator (`BASE_CheckChatValid` — always returns `1`).
#[inline]
pub const fn check_chat_valid(_chat: &[u8]) -> i8 {
    1
}

/// Applies curse replacement rules in place inside a 128-byte NUL-terminated buffer (`BASE_TransCurse`).
pub fn trans_curse(buf: &mut [u8; 128], rules: &[CurseRule]) {
    loop {
        let mut found = false;
        let current_len = c_str_bytes(buf).len();

        for rule in rules {
            let orig = c_str_bytes(&rule.original);
            if orig.is_empty() {
                return;
            }
            let Some(pos) = buf[..current_len].windows(orig.len()).position(|w| w == orig) else {
                continue;
            };

            if is_clear_string2_ansi(&buf[..current_len], pos) == 0 {
                continue;
            }

            let rep = c_str_bytes(&rule.replacement);
            let suffix = &buf[(pos + orig.len())..current_len];

            let mut next = [0u8; 128];
            let mut out = 0usize;
            let copy_part = |dst: &mut [u8; 128], cursor: &mut usize, src: &[u8]| {
                let avail = 127usize.saturating_sub(*cursor);
                let n = avail.min(src.len());
                dst[*cursor..(*cursor + n)].copy_from_slice(&src[..n]);
                *cursor += n;
            };

            copy_part(&mut next, &mut out, &buf[..pos.min(127)]);
            copy_part(&mut next, &mut out, rep);
            copy_part(&mut next, &mut out, suffix);
            next[out] = 0;

            *buf = next;
            found = true;
            break;
        }

        if !found {
            break;
        }
    }
}

/// Wraps CP1252/ASCII chat text into fixed 128-byte NUL-terminated line buffers (`BASE_WrapChatText`).
pub fn wrap_chat_text_into(text: &[u8], max_line_len: usize, out_lines: &mut [[u8; 128]]) -> usize {
    let s = c_str_bytes(text);
    if s.is_empty() || out_lines.is_empty() || max_line_len == 0 {
        return 0;
    }
    let limit = max_line_len.min(127);
    let max_lines = out_lines.len();
    let mut n_lines = 0usize;
    let mut cursor = 0usize;

    while cursor < s.len() && n_lines < max_lines {
        let rem = &s[cursor..];
        if rem.len() <= limit {
            out_lines[n_lines][..rem.len()].copy_from_slice(rem);
            out_lines[n_lines][rem.len()] = 0;
            n_lines += 1;
            break;
        }

        let mut cut = limit;
        let mut skip = 0usize;
        if rem[limit] == b' ' {
            cut = limit;
            skip = 1;
        } else {
            let half = limit / 2;
            let mut k = limit - 1;
            while k >= half && k > 0 {
                if rem[k] == b' ' {
                    cut = k;
                    skip = 1;
                    break;
                }
                k -= 1;
            }
        }

        out_lines[n_lines][..cut].copy_from_slice(&rem[..cut]);
        out_lines[n_lines][cut] = 0;
        n_lines += 1;
        cursor += cut + skip;
    }

    n_lines
}

/// Validates guild or subguild names (`CheckGuildName`), rejecting spaces/underscores on
/// main guilds and full-width blank pairs (`0xA1, 0xA1`, signed `-95`).
pub fn check_guild_name(guild_name: &[u8], subguild: bool) -> i8 {
    let s = c_str_bytes(guild_name);
    if !subguild && s.iter().any(|&b| b == b' ' || b == b'_') {
        return 0;
    }
    if s.len() < 2 {
        return 1;
    }
    if s.windows(2).any(|w| w[0] == 0xA1 && w[1] == 0xA1) {
        return 0;
    }
    1
}
