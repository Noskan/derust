//! Safe CP1252 / Korean character name validation, checksums, and `EnglishTable` translation (`Basedef.cpp`).

use crate::tables::{MAX_ENGLISH, NAME_LENGTH};

fn cstr_slice(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

/// Validates a character/mob name matching `Basedef.cpp::BASE_CheckValidString`.
///
/// ```rust
/// use tmsrv_core::strings::check_valid_string;
/// assert!(check_valid_string(b"Hero-01\0"));
/// assert!(!check_valid_string(b"ab\0"));
/// assert!(!check_valid_string(b"bad name\0"));
/// ```
#[must_use]
pub fn check_valid_string(buf: &[u8]) -> bool {
    let s = cstr_slice(buf);
    let size = s.len();
    if !(4..NAME_LENGTH).contains(&size) {
        return false;
    }
    let mut j = 0;
    while j < size {
        let x = s[j];
        if x >= 0x80 {
            j += 1;
            if j >= size {
                return false;
            }
        } else if !x.is_ascii_alphanumeric() && x != b'-' {
            return false;
        }
        j += 1;
    }
    true
}

/// Checks whether a little-endian 2-byte sequence falls inside KS X 1001 Hangul syllables (`BASE_CheckHangul`).
#[must_use]
#[inline]
pub const fn check_hangul(word: u16) -> bool {
    let x = (word & 0xFF) as u8;
    let y = (word >> 8) as u8;
    x >= 0xB0 && x <= 0xC9 && y >= 0xA1
}

/// Replaces `' '` (`0x20`) with `'_'` (`0x5F`) up to the first NUL terminator (`BASE_SpaceToUnderBar`).
pub fn space_to_underbar(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        if *b == 0 {
            break;
        }
        if *b == b' ' {
            *b = b'_';
        }
    }
}

/// Replaces `'_'` (`0x5F`) with `' '` (`0x20`) up to the first NUL terminator (`BASE_UnderBarToSpace`).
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

/// Computes `BASE_GetSum` with exact C++ signed-char arithmetic and legacy fall-through semantics.
///
/// Note: Intentionally reproduces the missing `else if` chain in `Basedef.cpp:1392-1410` so
/// characterization (`CaseStrings`) and wire checksums remain bitwise identical.
#[must_use]
pub fn get_sum(buf: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    for (i, &raw) in buf.iter().enumerate() {
        let p = raw as i8 as i32;
        let m = i % 7;
        if m == 0 {
            sum = sum.wrapping_add(p / 2);
        }
        if m == 1 {
            sum = sum.wrapping_add(p ^ 0xFF);
        }
        if m == 2 {
            sum = sum.wrapping_add(p.wrapping_mul(3));
        }
        if m == 3 {
            sum = sum.wrapping_add(p.wrapping_mul(2));
        }
        if m == 4 {
            sum = sum.wrapping_sub(p / 7);
        }
        if m == 5 {
            sum = sum.wrapping_sub(p);
        } else {
            sum = sum.wrapping_add(p / 3);
        }
    }
    sum
}

/// Computes `BASE_GetSum2` with exact C++ signed-char arithmetic and legacy fall-through semantics.
#[must_use]
pub fn get_sum2(buf: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    for (i, &raw) in buf.iter().enumerate() {
        let p = raw as i8 as i32;
        let m = i % 9;
        if m == 0 {
            sum = sum.wrapping_add(p.wrapping_mul(2));
        }
        if m == 1 {
            sum = sum.wrapping_add(p ^ 0xFF);
        }
        if m == 2 {
            sum = sum.wrapping_add(p / 3);
        }
        if m == 3 {
            sum = sum.wrapping_add(p.wrapping_mul(2));
        }
        if m == 4 {
            sum = sum.wrapping_sub(p ^ 0x5A);
        }
        if m == 5 {
            sum = sum.wrapping_sub(p);
        } else {
            sum = sum.wrapping_add(p / 5);
        }
    }
    sum
}

const ENGLISH_HASH_MASK: usize = 1023;

#[inline]
fn hash_key_u128(k: u128) -> usize {
    let folded = (k as u64) ^ ((k >> 64) as u64);
    (folded.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 54) as usize & ENGLISH_HASH_MASK
}

/// Bounded Korean->English mob/item translation table (`g_pEnglish[MAX_ENGLISH][3][NAME_LENGTH]`).
///
/// Fixes the `memset(..., 19200)` partial initialization and unbounded `strcpy` in `Basedef.cpp`.
#[derive(Debug, Clone)]
pub struct EnglishTable {
    entries: Vec<([u8; NAME_LENGTH], [u8; NAME_LENGTH], [u8; NAME_LENGTH])>,
    keys_u128: Vec<u128>,
    index: Vec<u16>,
    used_len: usize,
}

impl Default for EnglishTable {
    fn default() -> Self {
        Self::new()
    }
}

fn copy_cstr_padded(src: &[u8]) -> [u8; NAME_LENGTH] {
    let mut dst = [0u8; NAME_LENGTH];
    let s = cstr_slice(src);
    let n = s.len().min(NAME_LENGTH.saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
    dst
}

impl EnglishTable {
    /// Allocates a fully zero-initialized 600-entry translation table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: vec![([0; NAME_LENGTH], [0; NAME_LENGTH], [0; NAME_LENGTH]); MAX_ENGLISH],
            keys_u128: vec![0u128; MAX_ENGLISH],
            index: vec![u16::MAX; 1024],
            used_len: 0,
        }
    }

    /// Resets populated entries to zero while preserving capacity.
    pub fn clear(&mut self) {
        let len = self.used_len;
        self.entries[..len].fill(([0; NAME_LENGTH], [0; NAME_LENGTH], [0; NAME_LENGTH]));
        self.keys_u128[..len].fill(0);
        self.index.fill(u16::MAX);
        self.used_len = 0;
    }

    fn insert_index(&mut self, idx: usize, key: u128) {
        if key == 0 {
            return;
        }
        let mut h = hash_key_u128(key);
        loop {
            let cur = self.index[h];
            if cur == u16::MAX {
                self.index[h] = idx as u16;
                return;
            }
            if self.keys_u128[cur as usize] == key {
                if idx < cur as usize {
                    self.index[h] = idx as u16;
                }
                return;
            }
            h = (h + 1) & ENGLISH_HASH_MASK;
        }
    }

    fn rebuild_index(&mut self) {
        self.index.fill(u16::MAX);
        for idx in 0..self.used_len {
            let k = self.keys_u128[idx];
            if k != 0 {
                self.insert_index(idx, k);
            }
        }
    }

    /// Sets slot `idx` (`0..MAX_ENGLISH`) with bounded NUL-terminated `[key, mid, translated]` strings.
    pub fn set(&mut self, idx: usize, key: &[u8], mid: &[u8], translated: &[u8]) {
        if let Some(slot) = self.entries.get_mut(idx) {
            let prev = self.keys_u128[idx];
            slot.0 = copy_cstr_padded(key);
            slot.1 = copy_cstr_padded(mid);
            slot.2 = copy_cstr_padded(translated);
            let next = u128::from_ne_bytes(slot.0);
            self.keys_u128[idx] = next;
            self.used_len = self.used_len.max(idx + 1);
            if prev != 0 && prev != next {
                self.rebuild_index();
            } else {
                self.insert_index(idx, next);
            }
        }
    }

    /// Updates column `2` (`translated`) for the first entry matching `needle` on key (`0`) or mid (`1`).
    pub fn update_mid_translation(&mut self, needle: &[u8], translated: &[u8]) -> bool {
        let trimmed = cstr_slice(needle);
        for slot in self.entries.iter_mut().take(self.used_len) {
            if cstr_slice(&slot.0) == trimmed || cstr_slice(&slot.1) == trimmed {
                slot.2 = copy_cstr_padded(translated);
                return true;
            }
        }
        false
    }

    /// Translates `buf` in-place via linear slot lookup matching `BASE_GetEnglish` safely within `buf.len()`.
    ///
    /// ```rust
    /// use tmsrv_core::strings::EnglishTable;
    /// let mut tbl = EnglishTable::new();
    /// tbl.set(0, b"Porco_K", b"", b"Porco");
    /// let mut name = *b"Porco_K\0\0\0\0\0\0\0\0\0";
    /// assert!(tbl.translate_in_place(&mut name));
    /// assert!(name.starts_with(b"Porco\0"));
    /// ```
    pub fn translate_in_place(&self, buf: &mut [u8]) -> bool {
        let needle = cstr_slice(buf);
        for (key, _, translated) in &self.entries {
            if cstr_slice(key) == needle {
                let rep = cstr_slice(translated);
                let max_copy = buf.len().saturating_sub(1).min(rep.len());
                buf[..max_copy].copy_from_slice(&rep[..max_copy]);
                if max_copy < buf.len() {
                    buf[max_copy] = 0;
                }
                return true;
            }
        }
        false
    }

    /// O(1) open-addressed `u128` lookup matching [`Self::translate_in_place`] first-slot priority.
    pub fn translate_in_place_soa(&self, buf: &mut [u8]) -> bool {
        let needle = cstr_slice(buf);
        if needle.len() >= NAME_LENGTH {
            return false;
        }
        let mut padded = [0u8; NAME_LENGTH];
        padded[..needle.len()].copy_from_slice(needle);
        let key_u128 = u128::from_ne_bytes(padded);
        let found = if key_u128 == 0 {
            self.keys_u128.iter().position(|&k| k == 0)
        } else {
            let mut h = hash_key_u128(key_u128);
            loop {
                let cur = self.index[h];
                if cur == u16::MAX {
                    break None;
                }
                if self.keys_u128[cur as usize] == key_u128 {
                    break Some(cur as usize);
                }
                h = (h + 1) & ENGLISH_HASH_MASK;
            }
        };
        if let Some(pos) = found {
            let rep = cstr_slice(&self.entries[pos].2);
            let max_copy = buf.len().saturating_sub(1).min(rep.len());
            buf[..max_copy].copy_from_slice(&rep[..max_copy]);
            if max_copy < buf.len() {
                buf[max_copy] = 0;
            }
            return true;
        }
        false
    }
}
