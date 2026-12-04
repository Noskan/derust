//! Safe Rust binary/text game-data loaders, XOR/checksum codecs, and boot parsers.
//!
//! Completes `server/common/BaseLoaders.cpp`, remaining `server/common/Basedef.cpp`
//! utilities, and TMSrv boot loaders (`CNPCGene.cpp`, `CReadFiles.cpp`, `Server_Config.cpp`).

pub mod binary;
pub mod config;
pub mod guild_names;
pub mod language;
pub mod level_item;
pub mod npc_gen;
pub mod runtime_files;
pub mod settings;
pub mod world_tables;

use std::fs;
use std::path::Path;

use dbsrv_core::protocol::MOB_SIZE;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::mob_codec::decode_mob;

use crate::strings::{EnglishTable, get_sum, get_sum2};
use crate::tables::NAME_LENGTH;

/// Scalar byte-wise XOR transform matching legacy C++ `temp[i] ^= key` loops.
#[inline]
pub fn xor_bytes_scalar(buf: &mut [u8], key: u8) {
    for b in buf {
        *b ^= key;
    }
}

/// Auto-vectorized 64-byte chunked XOR transform matching [`xor_bytes_scalar`] identically.
#[inline]
pub fn xor_bytes_simd(buf: &mut [u8], key: u8) {
    let (chunks, rem) = buf.as_chunks_mut::<64>();
    for chunk in chunks {
        for slot in chunk.iter_mut() {
            *slot ^= key;
        }
    }
    for b in rem {
        *b ^= key;
    }
}

/// Chunk-unrolled modulo-7 signed-byte checksum matching [`crate::strings::get_sum`].
///
/// Processes `7`-byte periods cleanly in unrolled lanes before trailing bytes.
///
/// ```rust
/// use tmsrv_core::loaders::get_sum_simd;
/// use tmsrv_core::strings::get_sum;
/// let sample = b"Attribute_And_Language_Checksum_Sample_Data_1234";
/// assert_eq!(get_sum_simd(sample), get_sum(sample));
/// ```
#[must_use]
pub fn get_sum_simd(data: &[u8]) -> i32 {
    let mut c0 = 0i32;
    let mut c1 = 0i32;
    let mut c2 = 0i32;
    let mut c3 = 0i32;
    let mut c4 = 0i32;
    let mut c5 = 0i32;
    let mut c6 = 0i32;

    let (chunks, rem) = data.as_chunks::<7>();
    for g in chunks {
        let b0 = i32::from(g[0] as i8);
        let b1 = i32::from(g[1] as i8);
        let b2 = i32::from(g[2] as i8);
        let b3 = i32::from(g[3] as i8);
        let b4 = i32::from(g[4] as i8);
        let b5 = i32::from(g[5] as i8);
        let b6 = i32::from(g[6] as i8);
        c0 = c0.wrapping_add(b0 / 2 + b0 / 3);
        c1 = c1.wrapping_add((b1 ^ 0xFF) + b1 / 3);
        c2 = c2.wrapping_add(b2 * 3 + b2 / 3);
        c3 = c3.wrapping_add(b3 * 2 + b3 / 3);
        c4 = c4.wrapping_add(-(b4 / 7) + b4 / 3);
        c5 = c5.wrapping_sub(b5);
        c6 = c6.wrapping_add(b6 / 3);
    }

    let tail_base = data.len() - rem.len();
    let tail = get_sum_with_offset(rem, tail_base % 7);
    c0.wrapping_add(c1)
        .wrapping_add(c2)
        .wrapping_add(c3)
        .wrapping_add(c4)
        .wrapping_add(c5)
        .wrapping_add(c6)
        .wrapping_add(tail)
}

fn get_sum_with_offset(data: &[u8], start_mod: usize) -> i32 {
    let mut sum = 0i32;
    for (idx, &raw) in data.iter().enumerate() {
        let p = i32::from(raw as i8);
        let m = (idx + start_mod) % 7;
        match m {
            0 => sum = sum.wrapping_add(p / 2),
            1 => sum = sum.wrapping_add(p ^ 0xFF),
            2 => sum = sum.wrapping_add(p * 3),
            3 => sum = sum.wrapping_add(p * 2),
            4 => sum = sum.wrapping_sub(p / 7),
            5 => sum = sum.wrapping_sub(p),
            _ => {}
        }
        if m != 5 {
            sum = sum.wrapping_add(p / 3);
        }
    }
    sum
}

/// Chunk-unrolled modulo-9 signed-byte checksum matching [`crate::strings::get_sum2`].
///
/// ```rust
/// use tmsrv_core::loaders::get_sum2_simd;
/// use tmsrv_core::strings::get_sum2;
/// let sample = b"ItemList_Binary_Xor_Checksum_Validation_Sample";
/// assert_eq!(get_sum2_simd(sample), get_sum2(sample));
/// ```
#[must_use]
pub fn get_sum2_simd(data: &[u8]) -> i32 {
    let mut acc = [0i32; 9];
    let (chunks, rem) = data.as_chunks::<9>();
    for g in chunks {
        let p = [
            i32::from(g[0] as i8),
            i32::from(g[1] as i8),
            i32::from(g[2] as i8),
            i32::from(g[3] as i8),
            i32::from(g[4] as i8),
            i32::from(g[5] as i8),
            i32::from(g[6] as i8),
            i32::from(g[7] as i8),
            i32::from(g[8] as i8),
        ];
        acc[0] = acc[0].wrapping_add(p[0] * 2 + p[0] / 5);
        acc[1] = acc[1].wrapping_add((p[1] ^ 0xFF) + p[1] / 5);
        acc[2] = acc[2].wrapping_add(p[2] / 3 + p[2] / 5);
        acc[3] = acc[3].wrapping_add(p[3] * 2 + p[3] / 5);
        acc[4] = acc[4].wrapping_add(-(p[4] ^ 0x5A) + p[4] / 5);
        acc[5] = acc[5].wrapping_sub(p[5]);
        acc[6] = acc[6].wrapping_add(p[6] / 5);
        acc[7] = acc[7].wrapping_add(p[7] / 5);
        acc[8] = acc[8].wrapping_add(p[8] / 5);
    }
    let mut total = acc.into_iter().fold(0i32, i32::wrapping_add);
    let tail_off = data.len() - rem.len();
    total = total.wrapping_add(get_sum2_with_offset(rem, tail_off % 9));
    total
}

fn get_sum2_with_offset(data: &[u8], start_mod: usize) -> i32 {
    let mut sum = 0i32;
    for (idx, &raw) in data.iter().enumerate() {
        let p = i32::from(raw as i8);
        let m = (idx + start_mod) % 9;
        match m {
            0 => sum = sum.wrapping_add(p * 2),
            1 => sum = sum.wrapping_add(p ^ 0xFF),
            2 => sum = sum.wrapping_add(p / 3),
            3 => sum = sum.wrapping_add(p * 2),
            4 => sum = sum.wrapping_sub(p ^ 0x5A),
            5 => sum = sum.wrapping_sub(p),
            _ => {}
        }
        if m != 5 {
            sum = sum.wrapping_add(p / 5);
        }
    }
    sum
}

/// Validates legacy single-byte termination at index `target` (`Basedef.cpp::IsClearString3`).
#[must_use]
#[inline]
pub fn is_clear_string3(bytes: &[u8], target: usize) -> bool {
    bytes.get(target).is_some_and(|&b| b != 0)
}

/// Computes days elapsed minus 3 since Unix epoch (`Basedef.cpp::BASE_GetWeekNumber`).
#[must_use]
#[inline]
pub const fn get_week_number(now_secs: i64) -> i32 {
    let day = if now_secs >= 0 {
        (now_secs as u64 / 86_400) as i64
    } else {
        now_secs / 86_400
    };
    (day - 3) as i32
}

/// Decodes a C `atoi`-compatible ASCII integer directly from `&[u8]` (returns `0` on non-numeric prefix).
#[must_use]
#[inline]
pub fn parse_c_int_bytes(mut s: &[u8]) -> i32 {
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() {
            s = &s[1..];
        } else {
            break;
        }
    }
    let mut neg = false;
    match s.first() {
        Some(b'-') => {
            neg = true;
            s = &s[1..];
        }
        Some(b'+') => s = &s[1..],
        _ => {}
    }
    let mut acc = 0i64;
    for &b in s {
        if !b.is_ascii_digit() {
            break;
        }
        acc = acc.saturating_mul(10).saturating_add(i64::from(b - b'0'));
    }
    if neg { (-acc) as i32 } else { acc as i32 }
}

/// Strips trailing `\r` / `\n` from a byte line.
#[must_use]
#[inline]
pub fn trim_c_eol(mut line: &[u8]) -> &[u8] {
    while let Some(&b) = line.last() {
        if b == b'\r' || b == b'\n' {
            line = &line[..line.len() - 1];
        } else {
            break;
        }
    }
    line
}

/// Extracts next whitespace-delimited token from `s`, returning `(token, rest)`.
#[must_use]
#[inline]
pub fn next_ws_token(mut s: &[u8]) -> (&[u8], &[u8]) {
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() || b == 0 {
            s = &s[1..];
        } else {
            break;
        }
    }
    let mut end = 0usize;
    while end < s.len() && !s[end].is_ascii_whitespace() && s[end] != 0 {
        end += 1;
    }
    (&s[..end], &s[end..])
}

/// Uppercases ASCII lowercase bytes in place (`W2StrUpper` behavior on single-byte strings).
#[inline]
pub fn ascii_upper_in_place(buf: &mut [u8]) {
    for b in buf {
        *b = b.to_ascii_uppercase();
    }
}

/// Case-insensitive ASCII equality helper matching `strcmp` after `W2StrUpper`.
#[must_use]
#[inline]
pub fn eq_ascii_upper(a: &[u8], upper_b: &[u8]) -> bool {
    a.len() == upper_b.len() && a.iter().zip(upper_b).all(|(&x, &y)| x.to_ascii_uppercase() == y)
}

/// Decodes a `STRUCT_MOB` binary record, applying `mob_name`, optional `EnglishTable`, and `BaseScore = CurrentScore` (`MobSpawnSystem.cpp::ReadMob`).
#[must_use]
pub fn read_mob_bytes(raw: &[u8], mob_name: &[u8], english: Option<&EnglishTable>) -> Option<Mob> {
    if raw.is_empty() {
        return None;
    }
    let mut padded = [0u8; MOB_SIZE];
    let n = raw.len().min(MOB_SIZE);
    padded[..n].copy_from_slice(&raw[..n]);
    let mut mob = decode_mob(&padded);
    mob.mob_name.fill(0);
    let name_len = mob_name.len().min(NAME_LENGTH);
    mob.mob_name[..name_len].copy_from_slice(&mob_name[..name_len]);
    mob.mob_name[NAME_LENGTH - 1] = 0;
    if let Some(tbl) = english {
        tbl.translate_in_place_soa(&mut mob.mob_name);
    }
    mob.base_score = mob.current_score;
    Some(mob)
}

/// Reads a template `STRUCT_MOB` file from `dir / mob_name` (`MobSpawnSystem.cpp::ReadMob`).
#[must_use]
pub fn read_mob_file(dir: &Path, mob_name: &str, english: Option<&EnglishTable>) -> Option<Mob> {
    let raw = fs::read(dir.join(mob_name)).ok()?;
    read_mob_bytes(&raw, mob_name.as_bytes(), english)
}

#[doc(hidden)]
pub fn _checksum_parity_check(buf: &[u8]) -> (i32, i32) {
    (get_sum(buf), get_sum2(buf))
}
